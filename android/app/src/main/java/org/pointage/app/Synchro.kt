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

    /** Dépose dans la boîte mes photos pas encore déposées (liste distincte de celle du nœud). */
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

    /** Télécharge les photos référencées et absentes ; 404 ou fichier invalide : on réessaiera plus tard. */
    private fun telechargerPhotosBoite(b: Boite) {
        dossier.mkdirs()
        for (e in photos()) {
            val hash = e.getJSONObject("corps").optString("fichier")
            val f = File(dossier, hash)
            if (f.exists() || !Regex("[0-9a-f]{64}").matches(hash)) continue
            val enveloppe = b.lireFichier(appareil.nomFichierBoite(hash)) ?: continue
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
            // Le fichier d'abord, pour qu'il soit là quand l'événement arrive.
            deposerPhotos(r, cleDuNoeud())
            val rep = JSONObject(r.post("/api/evenements", lot(envoi)))
            val acquis = rep.optJSONArray("acquis") ?: JSONArray()
            for (i in 0 until acquis.length()) appareil.confirmer(acquis.getJSONObject(i).getString("hash"))
            if (rep.has("rejet")) error("Refusé par le nœud : ${rep.getString("rejet")}")
        }
        recevoir(r)
        // Encore après la réception : un nœud tout juste rattaché n'est connu qu'à partir d'ici.
        deposerPhotos(r, cleDuNoeud())
        telechargerPhotos(r)
    }

    /** Identité du nœud de l'entreprise : un nœud remplacé ou rattaché après coup n'a encore aucune photo. */
    private fun cleDuNoeud(): String =
        appareil.membres().filter { it.role == "noeud" }.map { it.cle }.sorted().joinToString(",").ifEmpty { "inconnu" }

    private fun photos(): List<JSONObject> {
        val tab = JSONArray(appareil.evenementsJson())
        return (0 until tab.length()).map { tab.getJSONObject(it) }.filter { it.optString("type") == "message.photo" }
    }

    /**
     * Envoie par PUT les photos que l'appareil a et que ce nœud n'a pas encore reçues de lui : les miennes,
     * mais aussi celles reçues par la boîte, qu'un appareil sans nœud n'a pas pu lui donner. Idempotent
     * (le nœud répond 204 s'il l'a déjà) ; la liste est tenue par nœud, pour qu'un nouveau nœud les reçoive toutes.
     */
    private fun deposerPhotos(r: Reseau, noeud: String) {
        val cle = "photos_envoyees:$noeud"
        val envoyes = prefs.getStringSet(cle, emptySet())!!.toMutableSet()
        for (e in photos()) {
            val hash = e.getJSONObject("corps").optString("fichier")
            val f = File(dossier, hash)
            if (hash in envoyes || !f.exists()) continue
            val chemin = "/api/fichiers/$hash"
            // Une photo refusée (trop lourde, abîmée) ne bloque pas les autres ; on la retentera.
            runCatching { r.put(chemin, f.readBytes(), mapOf("x-pointage-auth" to appareil.enteteAuth("PUT $chemin"))) }
                .onSuccess {
                    envoyes.add(hash)
                    prefs.edit().putStringSet(cle, envoyes).apply()
                }
        }
    }

    /** Télécharge par GET les photos référencées et absentes ; une photo introuvable ne bloque pas les autres. */
    private fun telechargerPhotos(r: Reseau) {
        dossier.mkdirs()
        for (e in photos()) {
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

    fun recevoir(r: Reseau) {
        val depuis = prefs.getLong("rang", 0)
        val auth = appareil.enteteAuth("GET /api/evenements")
        val evs = JSONObject(r.get("/api/evenements?depuis=$depuis", mapOf("x-pointage-auth" to auth)))
            .getJSONArray("evenements")
        if (evs.length() == 0) return
        val lot = (0 until evs.length()).map { evs.getJSONObject(it) }
        appareil.recevoir(lot.map { Envoi(it.getString("charge"), it.getString("sig")) })
        prefs.edit().putLong("rang", lot.maxOf { it.getLong("rang") }).apply()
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

/** Dossier des photos de l'appareil : filesDir/fichiers/<sha256>. */
fun dossierFichiers(contexte: Context) = File(contexte.filesDir, "fichiers")

fun sha256(octets: ByteArray): String =
    java.security.MessageDigest.getInstance("SHA-256").digest(octets).joinToString("") { "%02x".format(it) }
