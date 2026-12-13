package org.pointage.app

import android.content.Context
import android.content.SharedPreferences
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.io.File
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject
import uniffi.pointage_ffi.Appareil
import uniffi.pointage_ffi.Envoi

/** Échange avec le nœud, partagé par l'écran (Etat) et la synchro en arrière-plan. */
class Synchro(
    private val appareil: Appareil,
    private val prefs: SharedPreferences,
    private val dossier: File,
    /** Réseau non facturé à l'usage (Wi-Fi) : le rattrapage des chantiers clôturés peut s'y faire. */
    private val reseauLibre: () -> Boolean = { false },
) {

    /**
     * Synchronise avec le nœud et avec la boîte aux lettres, chacun s'il est configuré.
     * Si les deux échouent, la première erreur remonte ; sans rien de configuré : rien, sans erreur.
     */
    fun lancer() {
        val erreurs = listOf(::viaNoeud, ::viaBoite).mapNotNull { runCatching(it).exceptionOrNull() }
        erreurs.firstOrNull()?.let { throw it }
        if (prefs.getString("noeud", null) != null || prefs.getString("boite", null) != null) {
            prefs.edit().putLong("derniere_synchro", System.currentTimeMillis()).apply()
        }
    }

    /** Dépose les événements pas encore déposés, puis lit la suite depuis le dernier rang. */
    fun viaBoite() {
        val adresse = prefs.getString("boite", null) ?: return
        val id = appareil.idBoite() ?: return
        val b = Boite(adresse, id, appareil.jetonBoite() ?: return)
        // Les photos d'abord, pour qu'elles soient là quand l'événement arrive.
        deposerPhotosBoite(b)
        for (e in appareil.aDeposer()) {
            b.deposer(e.octets)
            appareil.marquerDepose(e.hash)
        }
        // Par pages : le serveur rend au plus 500 enveloppes à la fois.
        while (true) {
            val page = b.lire(prefs.getLong("rang_boite", 0))
            if (page.isEmpty()) break
            appareil.recevoirEnveloppes(page.map { it.second })
            prefs.edit().putLong("rang_boite", page.maxOf { it.first }).apply()
        }
        telechargerPhotosBoite(b)
    }

    /**
     * Dépose dans la boîte mes photos pas encore déposées (liste distincte de celle du nœud).
     * Même avec un nœud : un collègue qui a rejoint par lien ne connaît que la boîte (ADR 0015).
     */
    private fun deposerPhotosBoite(b: Boite) {
        val deposees = prefs.getStringSet("photos_boite", emptySet())!!.toMutableSet()
        val moi = appareil.clePublique()
        for (e in photos().filter { it.optString("auteur") == moi }) {
            val hash = e.getJSONObject("corps").getString("fichier")
            val f = File(dossier, hash)
            if (hash in deposees || !f.exists()) continue
            val sceller = appareil.fichierPourBoite(hash, f.readBytes())
            b.deposerFichier(sceller.nom, sceller.enveloppe)
            deposees.add(hash)
            prefs.edit().putStringSet("photos_boite", deposees).apply()
        }
    }

    /**
     * Télécharge les photos référencées et absentes ; 404 ou fichier invalide : on réessaiera plus tard.
     * Expirée dans la boîte (410) : retenue pour ne plus la lui demander ; le nœud reste une source.
     */
    private fun telechargerPhotosBoite(b: Boite) {
        dossier.mkdirs()
        val expirees = prefs.getStringSet("photos_expirees_boite", emptySet())!!.toMutableSet()
        for (e in photosAttendues()) {
            val hash = e.getJSONObject("corps").optString("fichier")
            val f = File(dossier, hash)
            if (f.exists() || hash in expirees || !Regex("[0-9a-f]{64}").matches(hash)) continue
            val enveloppe = try {
                b.lireFichier(appareil.nomFichierBoite(hash))
            } catch (x: FichierExpire) {
                expirees.add(hash)
                prefs.edit().putStringSet("photos_expirees_boite", expirees).apply()
                null
            } ?: continue
            // L'ouverture vérifie le chiffrement et le SHA-256 du clair.
            val octets = runCatching { appareil.recevoirFichierBoite(hash, enveloppe) }.getOrNull() ?: continue
            val tmp = File(dossier, "$hash.tmp")
            tmp.writeBytes(octets)
            tmp.renameTo(f)
        }
    }

    /** Envoie les événements propres non confirmés au nœud, puis reçoit la suite. */
    private fun viaNoeud() {
        val r = Reseau(prefs.getString("noeud", null) ?: return)
        val envoi = appareil.aEnvoyer()
        if (envoi.isNotEmpty()) {
            val rep = JSONObject(r.post("/api/evenements", lot(envoi)))
            val acquis = rep.optJSONArray("acquis") ?: JSONArray()
            for (i in 0 until acquis.length()) appareil.confirmer(acquis.getJSONObject(i).getString("hash"))
            if (rep.has("rejet")) error("Refusé par le nœud : ${rep.getString("rejet")}")
        }
        recevoir(r)
        rattraper(r)
        donnerManquants(r)
        telechargerPhotos(r)
    }

    /** Fil ouvert à l'écran : ses photos sont téléchargées même s'il est clôturé. */
    @Volatile var canalAffiche: String? = null

    private fun photos(): List<JSONObject> {
        val tab = JSONArray(appareil.evenementsJson())
        return (0 until tab.length()).map { tab.getJSONObject(it) }.filter { it.optString("type") == "message.photo" }
    }

    /**
     * Photos à télécharger d'office : celles des chantiers ouverts et du fil affiché. Celles d'un chantier
     * clôturé attendent qu'on l'ouvre, pour qu'un nouvel inscrit ne charge pas tout l'historique (ADR 0011).
     */
    private fun photosAttendues(): List<JSONObject> {
        val tab = JSONArray(appareil.evenementsJson())
        val clos = mutableSetOf<String>()
        for (i in 0 until tab.length()) {
            val e = tab.getJSONObject(i)
            val canal = e.optJSONObject("corps")?.optString("canal") ?: continue
            when (e.optString("type")) {
                "canal.cloture" -> clos.add(canal)
                "canal.reouverture" -> clos.remove(canal)
            }
        }
        val affiche = canalAffiche
        return (0 until tab.length()).map { tab.getJSONObject(it) }
            .filter { it.optString("type") == "message.photo" }
            .filter { val c = it.getJSONObject("corps").optString("canal"); c !in clos || c == affiche }
    }

    /**
     * Le nœud dit quelles photos citées par le journal il n'a pas ; je dépose celles que j'ai, quel qu'en
     * soit l'auteur (ADR 0011). Rien à retenir de mon côté : c'est celui à qui il manque qui demande.
     */
    private fun donnerManquants(r: Reseau) {
        val chemin = "/api/fichiers/manquants"
        // Un nœud plus ancien ne connaît pas la route : on n'en fait pas une erreur de synchro.
        val rep = runCatching { JSONObject(r.get(chemin, mapOf("x-pointage-auth" to appareil.enteteAuth("GET $chemin")))) }
            .getOrNull() ?: return
        val manquants = rep.optJSONArray("manquants") ?: return
        for (i in 0 until manquants.length()) {
            val hash = manquants.getString(i)
            val f = File(dossier, hash)
            if (!Regex("[0-9a-f]{64}").matches(hash) || !f.exists()) continue
            val put = "/api/fichiers/$hash"
            // Une photo refusée (trop lourde, abîmée) ne bloque pas les autres.
            runCatching { r.put(put, f.readBytes(), mapOf("x-pointage-auth" to appareil.enteteAuth("PUT $put"))) }
        }
    }

    /** Télécharge par GET les photos référencées et absentes ; une photo introuvable ne bloque pas les autres. */
    private fun telechargerPhotos(r: Reseau) {
        dossier.mkdirs()
        for (e in photosAttendues()) {
            val hash = e.getJSONObject("corps").optString("fichier")
            val f = File(dossier, hash)
            if (f.exists() || !Regex("[0-9a-f]{64}").matches(hash)) continue
            val chemin = "/api/fichiers/$hash"
            val octets = runCatching {
                r.getOctets(chemin, mapOf("x-pointage-auth" to appareil.enteteAuth("GET $chemin")))
            }.getOrNull() ?: continue
            // Le nom est le SHA-256 du contenu : on ne range rien d'autre.
            if (sha256(octets) != hash) continue
            val tmp = File(dossier, "$hash.tmp")
            tmp.writeBytes(octets)
            tmp.renameTo(f)
        }
    }

    /** Lit la suite du journal ; les messages des chantiers clôturés arrivent en maillons (ADR 0012). */
    fun recevoir(r: Reseau) {
        val depuis = prefs.getLong("rang", 0)
        val auth = appareil.enteteAuth("GET /api/evenements")
        val evs = JSONObject(r.get("/api/evenements?depuis=$depuis&differer=1", mapOf("x-pointage-auth" to auth)))
            .getJSONArray("evenements")
        if (evs.length() == 0) return
        appareil.recevoirLot(evs.toString())
        prefs.edit().putLong("rang", (0 until evs.length()).maxOf { evs.getJSONObject(it).getLong("rang") }).apply()
    }

    /**
     * Comble les maillons : le fil affiché tout de suite, sinon un chantier par synchro en Wi-Fi, pour que
     * l'historique finisse complet (le nœud ne peut pas cacher durablement un pointage derrière un maillon).
     */
    private fun rattraper(r: Reseau) {
        val attente = appareil.canauxEnAttente()
        val canal = canalAffiche?.takeIf { it in attente } ?: attente.firstOrNull()?.takeIf { reseauLibre() } ?: return
        val chemin = "/api/evenements/canal/$canal"
        val evs = JSONObject(r.get(chemin, mapOf("x-pointage-auth" to appareil.enteteAuth("GET $chemin"))))
            .getJSONArray("evenements")
        appareil.recevoirLot(evs.toString())
    }

    fun lot(envois: List<Envoi>) = JSONArray(envois.map {
        JSONObject().put("charge", it.charge).put("sig", it.sig)
    }).toString()

    companion object {
        private const val TACHE = "synchro"

        /** Planifie la synchro périodique (15 min, réseau requis) ; sans effet si déjà planifiée. */
        fun planifier(contexte: Context) {
            val requete = PeriodicWorkRequestBuilder<SynchroTravail>(15, TimeUnit.MINUTES)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .build()
            WorkManager.getInstance(contexte)
                .enqueueUniquePeriodicWork(TACHE, ExistingPeriodicWorkPolicy.KEEP, requete)
        }
    }
}

/**
 * Synchro en arrière-plan. Ouvre son propre accès au journal : SQLite sérialise
 * les écritures avec l'écran (busy_timeout dans le cœur).
 */
class SynchroTravail(contexte: Context, params: WorkerParameters) : CoroutineWorker(contexte, params) {
    override suspend fun doWork(): Result = runCatching { synchroniserEtNotifier(applicationContext) }
        .fold({ Result.success() }, { Result.retry() })
}

/** Vrai sur un réseau non facturé à l'usage (Wi-Fi le plus souvent). */
fun reseauLibre(contexte: Context): Boolean {
    val cm = contexte.getSystemService(Context.CONNECTIVITY_SERVICE) as android.net.ConnectivityManager
    return cm.activeNetwork != null && !cm.isActiveNetworkMetered
}

/** Dossier des photos de l'appareil : filesDir/fichiers/<sha256>. */
fun dossierFichiers(contexte: Context) = File(contexte.filesDir, "fichiers")

fun sha256(octets: ByteArray): String =
    java.security.MessageDigest.getInstance("SHA-256").digest(octets).joinToString("") { "%02x".format(it) }
