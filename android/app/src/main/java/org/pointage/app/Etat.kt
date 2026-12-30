package org.pointage.app

import android.app.Application
import android.content.Context
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import uniffi.pointage_ffi.Appareil
import uniffi.pointage_ffi.DefiConsole
import uniffi.pointage_ffi.ErreurPointage
import uniffi.pointage_ffi.Provenance
import uniffi.pointage_ffi.Rattachement
import uniffi.pointage_ffi.Voie
import uniffi.pointage_ffi.Journee
import uniffi.pointage_ffi.FicheChantier
import uniffi.pointage_ffi.SuggestionsEquipements

/** Écran affiché. Pas de bibliothèque de navigation : un état suffit. */
sealed interface Vue {
    data object Chantiers : Vue
    data object Semaine : Vue
    data object Equipe : Vue
    data object NouveauChantier : Vue
    /** Réglages de l'appareil ; `depuis` est l'onglet où revenir. */
    data class Parametres(val depuis: Vue) : Vue
    data class Fil(val canal: String) : Vue
    data class Saisie(val canal: String, val corrige: Journee? = null, val jour: String? = null) : Vue
}

/** Invitation émise, ni expirée ni utilisée ; le lien n'est connu que sur l'appareil qui l'a créée. */
data class InvitationEnCours(val empreinte: String, val role: String, val expire: Long, val lien: String?)

/** Un chantier, d'après les événements canal.* du journal. */
data class Chantier(val id: String, val client: String, val detail: String, val clos: Boolean, val dernier: Long)

class Etat(app: Application) : AndroidViewModel(app) {
    val appareil: Appareil = ouvrirAppareil(app)
    private val prefs = app.getSharedPreferences("pointage", Context.MODE_PRIVATE)

    /** La boîte annonce-t-elle un délai de synchro (ADR 0023) ? `null` tant qu'on ne l'a pas lu. */
    private var boiteADelai: Boolean? = null

    /** Fil ouvert à l'écran : la synchro y charge messages et photos même s'il est clôturé. */
    @Volatile private var canalAffiche: String? = null

    var noeud by mutableStateOf(appareil.noeud())
        private set
    var boite by mutableStateOf(appareil.boite())
        private set
    var role by mutableStateOf(appareil.role())
        private set
    var entreprise by mutableStateOf(appareil.entreprise())
        private set
    var evenements by mutableStateOf<List<JSONObject>>(emptyList())
    /** Fiche de chaque chantier (client, motif, équipements), corrections appliquées par le cœur. */
    var fiches by mutableStateOf<Map<String, FicheChantier>>(emptyMap())
        private set
    /** Hash de mes événements déjà partis (nœud ou boîte). */
    var envoyes by mutableStateOf<Set<String>>(emptySet())
    /** Heure de la dernière synchro réussie (0 : jamais). */
    var derniereSynchro by mutableStateOf(appareil.derniereSynchro())
        private set
    var noms by mutableStateOf<Map<String, String>>(emptyMap())
        private set

    /** Une seule rotation automatique de clé à la fois (ADR 0014). Déclaré avant `init`, qui l'utilise via recharger(). */
    private val rotationEnCours = java.util.concurrent.atomic.AtomicBoolean(false)

    /** L'entreprise a déjà un nœud membre : un QR de rattachement est alors refusé. */
    var aUnNoeud by mutableStateOf(false)
        private set
    var message by mutableStateOf<String?>(null)
    var occupe by mutableStateOf(false)
        private set
    private var vueCourante by mutableStateOf<Vue>(Vue.Chantiers)
    /** Écrans visités avant celui-ci : le retour revient où l'on était, quel que soit le chemin. */
    private val pile = mutableListOf<Vue>()

    /** Écran affiché. Y affecter un autre écran l'empile : le retour y reviendra. */
    var vue: Vue
        get() = vueCourante
        set(v) {
            if (v == vueCourante) return
            pile.add(vueCourante)
            vueCourante = v
        }

    /** Changement d'onglet (barre basse) : les onglets sont des racines, la pile repart de zéro. */
    fun onglet(v: Vue) { pile.clear(); vueCourante = v }

    /** Remplace l'écran courant sans l'empiler (ex. après la création d'un chantier). */
    fun remplacer(v: Vue) { vueCourante = v }

    /** Retour général : l'écran précédent, sinon Chantiers. Faux s'il n'y a plus où revenir (on quitte l'appli). */
    fun retour(): Boolean {
        val precedent = pile.removeLastOrNull()
        if (precedent != null) { vueCourante = precedent; return true }
        if (vueCourante == Vue.Chantiers) return false
        vueCourante = Vue.Chantiers
        return true
    }

    /** Dernière semaine regardée (lundi, AAAA-MM-JJ) et position de la liste : gardées en quittant l'onglet. */
    var lundiSemaine by mutableStateOf<String?>(null)
    val defilementSemaine = androidx.compose.foundation.lazy.LazyListState()

    /** Dernier événement vu (hash) par chantier, gardé sur ce téléphone seulement. */
    var vus by mutableStateOf<Map<String, String>>(emptyMap())
        private set

    /** Réveils : null tant qu'on ne sait pas, false s'il n'y a aucun distributeur UnifiedPush. */
    var notifications by mutableStateOf<Arriere.Mode?>(null)

    /** Interrupteur « Notifications en arrière-plan » (activé par défaut). */
    var arrierePlan by mutableStateOf(prefs.getBoolean("arriere_plan", true))
        private set

    /** Vrai quand l'écran doit demander la permission d'afficher des notifications (Android 13+). */
    var demandeNotifications by mutableStateOf(false)

    val moi: String = appareil.clePublique()
    val membre get() = role != null

    init {
        recharger()
        initialiserVus()
        if (noeud != null || boite != null) {
            Synchro.planifier(app)
            synchroniser()
        }
        if (boite != null) activerNotifications()
    }

    /** Enregistre l'appareil auprès du distributeur et, une seule fois, demande la permission d'afficher. */
    private fun activerNotifications() {
        notifications = Arriere.appliquer(getApplication())
        if (Build.VERSION.SDK_INT >= 33 && !prefs.getBoolean("notifications_demandees", false)) {
            prefs.edit().putBoolean("notifications_demandees", true).apply()
            demandeNotifications = true
        }
    }

    private fun recharger() {
        val tab = JSONArray(appareil.evenementsJson())
        evenements = (0 until tab.length()).map { tab.getJSONObject(it) }
        fiches = appareil.fichesChantiers()
        envoyes = appareil.statutsEnvoi().toSet()
        val membres = appareil.membres()
        noms = membres.associate { it.cle to it.nom }
        aUnNoeud = membres.any { it.role == "noeud" }
        role = appareil.role()
        tournerApresInvitation()
        entreprise = appareil.entreprise()
        derniereSynchro = appareil.derniereSynchro()
    }

    /** Mise à jour de l'appli : l'historique existant est déjà lu, seules les nouveautés comptent (une seule fois). */
    private fun initialiserVus() {
        if (!prefs.getBoolean("vus_initialises", false)) {
            val ed = prefs.edit().putBoolean("vus_initialises", true)
            for (c in chantiers()) {
                if (!prefs.contains("vu_${c.id}")) fil(c.id).lastOrNull()?.let { ed.putString("vu_${c.id}", it.optString("hash")) }
            }
            ed.apply()
        }
        vus = prefs.all.filterKeys { it.startsWith("vu_") }
            .mapNotNull { (k, v) -> (v as? String)?.let { k.removePrefix("vu_") to it } }.toMap()
    }

    /** Fil ouvert : un chantier clôturé charge ses messages et ses photos maintenant, pas à l'inscription (ADR 0011, 0012). */
    fun afficherFil(canal: String) {
        canalAffiche = canal
        if (chantiers().firstOrNull { it.id == canal }?.clos == true) synchroniser()
    }

    /** Messages d'un chantier clôturé pas encore chargés (ADR 0012) : le fil l'indique pendant le chargement. */
    fun messagesEnAttente(canal: String): Boolean = runCatching { canal in appareil.canauxEnAttente() }.getOrDefault(false)

    /** Le fil est affiché : tout ce qu'il contient est lu. */
    fun marquerVu(canal: String) {
        val dernier = fil(canal).lastOrNull()?.optString("hash") ?: return
        if (vus[canal] == dernier) return
        prefs.edit().putString("vu_$canal", dernier).apply()
        vus = vus + (canal to dernier)
    }

    fun nonLus(canal: String): Int = compterNonLus(fil(canal), vus[canal], moi)

    private fun lancer(action: suspend () -> Unit) {
        if (occupe) return
        occupe = true
        viewModelScope.launch {
            try {
                action()
                message = null
            } catch (e: Exception) {
                message = (e as? ErreurPointage.Refus)?.detail ?: e.message ?: "Erreur"
            } finally {
                withContext(Dispatchers.Main) { recharger() }
                occupe = false
            }
        }
    }

    /** Rejoindre par un lien d'invitation, vers un nœud ou une boîte : tout se joue dans le cœur. */
    fun rejoindre(lien: String, adresse: String, prenom: String) = lancer {
        val voie = withContext(Dispatchers.IO) { appareil.rejoindre(lien, adresse, prenom) }
        noeud = appareil.noeud()
        boite = appareil.boite()
        Synchro.planifier(getApplication())
        if (voie == Voie.BOITE) activerNotifications()
    }

    /** Synchro complète, sur le fil appelant (hors du fil principal). */
    private fun synchro(discrete: Boolean = false): Boolean =
        appareil.synchroniser(canalAffiche, reseauLibre(getApplication()), discrete)

    fun synchroniser() = lancer { withContext(Dispatchers.IO) { synchro() } }

    /**
     * Synchro de premier plan, appelée en boucle par MainActivity : sans indicateur, sans
     * attendre une synchro déjà en cours, et une erreur réseau passagère n'est pas affichée
     * (le bouton ↻ la montre).
     */
    suspend fun synchroDiscrete() {
        if (noeud == null && boite == null) return
        try {
            if (withContext(Dispatchers.IO) { synchro(discrete = true) }) recharger()
        } catch (_: Exception) {
        }
        // La boîte vient peut-être d'annoncer (ou de cesser d'annoncer) un délai : le mode de fond en dépend.
        val adelai = withContext(Dispatchers.IO) { appareil.delaiBoite() != null }
        if (boite != null && adelai != boiteADelai) {
            boiteADelai = adelai
            notifications = Arriere.appliquer(getApplication())
        }
    }

    /** Délai (ms) que la boîte demande entre deux synchros, 0 si elle n'en demande pas. */
    fun delaiBoiteMs(): Long = (appareil.delaiBoite()?.toLong() ?: 0L) * 1_000L

    /** Mode autonome : l'entreprise naît sur cet appareil, sans nœud. */
    fun creer(entreprise: String, prenom: String) = lancer {
        withContext(Dispatchers.IO) { appareil.creerEntreprise(entreprise, prenom) }
    }

    /** Adresse du nœud (Paramètres) : enregistrée, puis première synchro. */
    fun reglerNoeud(adresse: String) {
        noeud = appareil.reglerNoeud(adresse)
        if (noeud != null) {
            Synchro.planifier(getApplication())
            synchroniser()
        }
    }

    fun reglerArrierePlan(actif: Boolean) {
        prefs.edit().putBoolean("arriere_plan", actif).apply()
        arrierePlan = actif
        notifications = Arriere.appliquer(getApplication())
    }

    /** Adresse de la boîte aux lettres (Paramètres) : enregistrée, puis première synchro. */
    fun reglerBoite(adresse: String) {
        boite = appareil.reglerBoite(adresse)
        if (boite != null) {
            Synchro.planifier(getApplication())
            synchroniser()
            activerNotifications()
        } else {
            notifications = Arriere.appliquer(getApplication())
        }
    }

    /** Signe et ajoute localement (hors ligne), puis tente la synchro. */
    fun emettre(type: String, corps: JSONObject, ensuite: () -> Unit = {}) = lancer {
        withContext(Dispatchers.IO) { appareil.emettre(type, corps.toString()) }
        withContext(Dispatchers.Main) { ensuite() }
        withContext(Dispatchers.IO) { runCatching { synchro() } }
    }

    /**
     * Brouillon à rattacher au chantier que l'on crée depuis la feuille Rattacher
     * (ADR 0018). Remis à null en quittant l'écran Nouveau chantier.
     */
    var brouillonARattacher by mutableStateOf<String?>(null)

    /** Rattache un de mes brouillons à un chantier : le cœur publie la journée correspondante. */
    fun rattacher(brouillon: String, canal: String) = lancer {
        withContext(Dispatchers.IO) { appareil.rattacherBrouillon(brouillon, canal) }
        withContext(Dispatchers.IO) { runCatching { synchro() } }
    }

    /** Supprime un de mes brouillons par un événement qui l'annule (rien ne s'efface). */
    fun supprimerBrouillon(brouillon: String) = lancer {
        withContext(Dispatchers.IO) { appareil.supprimerBrouillon(brouillon) }
        withContext(Dispatchers.IO) { runCatching { synchro() } }
    }

    /**
     * Émet canal.creation puis ouvre le fil du nouveau canal (son identifiant est le hash de l'événement).
     * Venu de la feuille Rattacher, le brouillon en attente y est rattaché aussitôt.
     */
    fun creerChantier(client: String, equipements: List<String>, motif: String) {
        val brouillon = brouillonARattacher
        creerPuisRattacher(client, equipements, motif, brouillon)
    }

    private fun creerPuisRattacher(client: String, equipements: List<String>, motif: String, brouillon: String?) = lancer {
        val canal = withContext(Dispatchers.IO) { appareil.creerChantier(client, equipements, motif) }
        if (brouillon != null) withContext(Dispatchers.IO) { appareil.rattacherBrouillon(brouillon, canal) }
        withContext(Dispatchers.Main) { remplacer(Vue.Fil(canal)) }
        withContext(Dispatchers.IO) { runCatching { synchro() } }
    }

    /** Clients déjà connus, corrections comprises, sans doublon (cœur). */
    fun clientsConnus(): List<String> = runCatching { appareil.clientsConnus() }.getOrDefault(emptyList())

    /** Étiquettes après ajout de la saisie : nettoyage et doublons réglés par le cœur. */
    fun ajouterEtiquette(client: String, liste: List<String>, saisie: String): List<String> =
        runCatching { appareil.ajouterEtiquette(client, liste, saisie) }.getOrDefault(liste)

    fun suggestionsEquipements(client: String, saisie: String, deja: List<String>): SuggestionsEquipements =
        runCatching { appareil.suggestionsEquipements(client, saisie, deja) }.getOrDefault(SuggestionsEquipements(emptyList(), null))

    /**
     * Feuille Infos : publie ce qui change, rien d'autre. Client (responsable) et motif
     * par canal.modification (ADR 0020), équipements ajoutés par canal.equipement (ADR 0019).
     */
    fun enregistrerChantier(canal: String, client: String?, motif: String?, nouveaux: List<String>, ensuite: () -> Unit) = lancer {
        withContext(Dispatchers.IO) {
            if (client != null || motif != null) appareil.modifierChantier(canal, client, motif)
            if (nouveaux.isNotEmpty()) appareil.ajouterEquipements(canal, nouveaux)
        }
        withContext(Dispatchers.Main) { ensuite() }
        withContext(Dispatchers.IO) { runCatching { synchro() } }
    }

    fun cloturer(canal: String, clos: Boolean) =
        emettre(if (clos) "canal.cloture" else "canal.reouverture", JSONObject().put("canal", canal))

    fun envoyerMessage(canal: String, texte: String, ensuite: () -> Unit) = emettre(
        "message.texte",
        JSONObject().put("canal", canal).put("texte", texte).put("apercu", texte.take(200)),
        ensuite,
    )

    /** Réduit la photo, la range sous son SHA-256, puis émet message.photo (le fichier part à la synchro). */
    fun envoyerPhoto(canal: String, uri: android.net.Uri) = lancer {
        withContext(Dispatchers.IO) {
            val app = getApplication<Application>()
            val octets = reduirePhoto(app, uri)
            val hash = rangerPhoto(app, octets)
            val corps = JSONObject().put("canal", canal).put("fichier", hash)
                .put("taille", octets.size).put("apercu", "Photo")
            appareil.emettre("message.photo", corps.toString())
        }
        withContext(Dispatchers.IO) { runCatching { synchro() } }
    }

    /**
     * Invitation comme la PWA : seul le hash du code entre dans le journal, le code
     * ne circule que dans le lien, valable 72 h. On arrive technicien : le rôle se change ensuite (ADR 0007).
     */
    fun inviter(lien: (String, String) -> Unit) {
        // Sans nœud, l'hôte du lien est la boîte (b=1). La clé n'est que dans le fragment (#).
        val base = noeud ?: boite
        if (base == null) {
            message = "Invitation impossible : configure d'abord le nœud ou la boîte."
            return
        }
        // Une invitation à moi encore valable plus d'un jour se réaffiche au lieu d'en créer une autre.
        val reutilisable = invitationsEnCours().lastOrNull {
            it.role == "technicien" && it.lien != null && it.expire - System.currentTimeMillis() > 24 * 3_600_000L
        }
        val cle = paramsCle()
        // Après une rotation, un ancien lien porte une clé périmée : on en crée un autre.
        if (reutilisable != null && reutilisable.lien!!.contains(cle)) {
            lien(reutilisable.lien, reutilisable.empreinte)
            return
        }
        val genre = if (noeud == null) "&b=1" else ""
        inviterAvec("technicien") { code, id, empreinte ->
            val url = "$base/#rejoindre=$code&e=$id$cle$genre&v=2"
            // Gardé sur ce téléphone seulement (le code n'est pas dans le journal) pour réafficher le QR.
            prefs.edit().putString("lien_$empreinte", url).apply()
            lien(url, empreinte)
        }
    }

    /** Change le rôle d'un membre (ADR 0007) ; le cœur refuse, par exemple, de retirer le dernier responsable. */
    /** Clés du lien d'invitation, lues par le cœur (ADR 0014). */
    private fun paramsCle(): String = appareil.parametresCleInvitation()

    /**
     * Retire un membre (ADR 0013) : seq_max = dernier numéro de sa chaîne connu ici, puis
     * nouvelle clé de l'équipe (ADR 0014), pour qu'il ne lise plus la boîte.
     */
    fun retirer(cle: String, prenom: String, fini: () -> Unit) = lancer {
        withContext(Dispatchers.IO) {
            val corps = JSONObject().put("membre", cle).put("seq_max", appareil.dernierSeq(cle))
                .put("apercu", "$prenom a été retiré de l'équipe")
            appareil.emettre("membre.exclusion", corps.toString())
            appareil.tournerCle()
        }
        withContext(Dispatchers.Main) { fini() }
        withContext(Dispatchers.IO) { runCatching { synchro() } }
    }

    /**
     * Mes invitations qui ne valent plus (utilisées ou expirées) : leur lien portait la clé
     * courante, on la change une fois (ADR 0014). Un nouveau venu entré par un lien d'avant une
     * rotation reçoit ainsi la clé courante. Rien si je ne suis pas responsable.
     */
    private fun tournerApresInvitation() {
        if (role != "responsable" || !rotationEnCours.compareAndSet(false, true)) return
        val evs = evenements
        viewModelScope.launch(Dispatchers.IO) {
            try {
                val utilisees = evs.filter { it.optString("type") == "membre" }
                    .mapNotNull { it.optJSONObject("corps")?.optString("code")?.takeIf { c -> c.isNotBlank() } }
                    .map { empreinteCode(it.trim().uppercase()) }.toSet()
                val maintenant = System.currentTimeMillis()
                val finies = evs.filter { it.optString("type") == "invitation" && it.optString("auteur") == moi }
                    .mapNotNull { it.optJSONObject("corps") }
                    .filter { it.optString("code_hash") in utilisees || it.optLong("expire") <= maintenant }
                    .map { it.optString("code_hash") }
                    .filter { prefs.contains("lien_$it") && !prefs.getBoolean("cle_tournee_$it", false) }
                if (finies.isNotEmpty()) {
                    appareil.tournerCle()
                    val ed = prefs.edit()
                    finies.forEach { ed.putBoolean("cle_tournee_$it", true) }
                    ed.apply()
                    withContext(Dispatchers.Main) { recharger() }
                    runCatching { synchro() }
                }
            } catch (_: Exception) {
            } finally {
                rotationEnCours.set(false)
            }
        }
    }


    fun changerRole(cle: String, prenom: String, role: String, fini: () -> Unit) {
        val corps = JSONObject().put("membre", cle).put("role", role)
            .put("apercu", "$prenom devient $role")
        emettre("membre.role", corps, fini)
    }

    /** Annule une invitation (ADR 0008) : son code ne sera plus accepté, le cœur refuse si elle a déjà servi. */
    fun annulerInvitation(empreinte: String, fini: () -> Unit) = lancer {
        // Le lien annulé portait la clé courante : on la change aussitôt (ADR 0014).
        withContext(Dispatchers.IO) {
            val corps = JSONObject().put("code_hash", empreinte).put("apercu", "Invitation annulée")
            appareil.emettre("invitation.annulation", corps.toString())
            appareil.tournerCle()
            prefs.edit().putBoolean("cle_tournee_$empreinte", true).apply()
        }
        withContext(Dispatchers.Main) { fini() }
        withContext(Dispatchers.IO) { runCatching { synchro() } }
    }

    /**
     * Console du nœud (ADR 0009) : le cœur vérifie que le QR vient bien de notre nœud,
     * signe le défi scanné sur l'ordinateur et l'envoie.
     */
    fun ouvrirConsole(defi: DefiConsole, fini: () -> Unit) = lancer {
        withContext(Dispatchers.IO) { appareil.accepterConsole(defi) }
        fini()
    }

    /**
     * Rattache un nœud vierge par QR (ADR 0010) : le cœur crée l'invitation « noeud », remet
     * au nœud tout le journal avec le code, puis règle son adresse.
     */
    fun rattacherNoeud(qr: Rattachement, fini: () -> Unit) = lancer {
        withContext(Dispatchers.IO) { appareil.rattacherNoeud(qr) }
        noeud = appareil.noeud()
        Synchro.planifier(getApplication())
        fini()
    }

    /** Qui a demandé la connexion à la console (navigateur, âge, adresse si connue), avant d'ouvrir. */
    fun lireProvenance(defi: DefiConsole, recu: (Provenance) -> Unit, echec: () -> Unit) = lancer {
        val p = try {
            withContext(Dispatchers.IO) { appareil.provenanceConsole(defi) }
        } catch (e: Exception) {
            echec()
            throw e
        }
        recu(p)
    }

    /** Invitation « noeud » : seul le code est utile, il va dans POINTAGE_INVITATION du nœud. */
    fun inviterNoeud(code: (String) -> Unit) = inviterAvec("noeud") { c, _, _ -> code(c) }

    /** Code d'invitation : 12 caractères sans ambiguïté de lecture, par groupes de 4. */
    private fun nouveauCode(): String {
        val alphabet = "ABCDEFGHJKMNPQRSTUVWXYZ23456789"
        val hasard = java.security.SecureRandom()
        return (0 until 12).joinToString("") { i ->
            (if (i > 0 && i % 4 == 0) "-" else "") + alphabet[hasard.nextInt(alphabet.length)]
        }
    }

    private fun inviterAvec(role: String, fin: (String, String, String) -> Unit) {
        val id = appareil.idEntreprise() ?: return
        val code = nouveauCode()
        val empreinte = empreinteCode(code)
        val corps = JSONObject().put("code_hash", empreinte).put("role", role)
            .put("expire", System.currentTimeMillis() + 72 * 3_600_000L)
        emettre("invitation", corps) { fin(code, id, empreinte) }
    }

    private fun empreinteCode(code: String): String =
        java.security.MessageDigest.getInstance("SHA-256").digest(code.toByteArray())
            .joinToString("") { "%02x".format(it) }

    // ---------- état dérivé du journal ----------

    /**
     * Invitations ni expirées, ni annulées, ni utilisées. Une adhésion (`membre`) porte le code en clair :
     * son SHA-256 (code normalisé en majuscules, comme le cœur) est le `code_hash` de l'invitation.
     */
    fun invitationsEnCours(): List<InvitationEnCours> {
        val maintenant = System.currentTimeMillis()
        val utilisees = evenements.filter { it.optString("type") == "membre" }
            .mapNotNull { it.optJSONObject("corps")?.optString("code")?.takeIf { c -> c.isNotBlank() } }
            .map { empreinteCode(it.trim().uppercase()) }.toSet()
        val annulees = evenements.filter { it.optString("type") == "invitation.annulation" }
            .mapNotNull { it.optJSONObject("corps")?.optString("code_hash") }.toSet()
        return evenements.filter { it.optString("type") == "invitation" }.mapNotNull { e ->
            val c = e.optJSONObject("corps") ?: return@mapNotNull null
            val h = c.optString("code_hash")
            val expire = c.optLong("expire")
            if (h in utilisees || h in annulees || expire <= maintenant) return@mapNotNull null
            val moi = e.optString("auteur") == moi
            InvitationEnCours(h, c.optString("role"), expire,
                if (moi) prefs.getString("lien_$h", null) else null)
        }.sortedBy { it.expire }
    }

    /** Dernier événement reçu de chaque membre (ts, à défaut recu_le), par clé. */
    fun derniereActivite(): Map<String, Long> {
        val m = HashMap<String, Long>()
        for (e in evenements) {
            val t = e.optLong("ts").takeIf { it > 0 } ?: e.optLong("recu_le")
            val a = e.optString("auteur")
            if (t > (m[a] ?: 0L)) m[a] = t
        }
        return m
    }

    /** (événements à envoyer ou déposer, enveloppes reçues pas encore admissibles) ; à appeler hors du fil principal. */
    fun enAttente(): Pair<Int, Int> {
        val envoi = maxOf(
            if (noeud != null) runCatching { appareil.aEnvoyer().size }.getOrDefault(0) else 0,
            if (boite != null) runCatching { appareil.aDeposer().size }.getOrDefault(0) else 0,
        )
        return envoi to appareil.enAttente().toInt()
    }

    fun chantiers(): List<Chantier> {
        val m = linkedMapOf<String, Chantier>()
        for (e in evenements) {
            val c = e.optJSONObject("corps") ?: continue
            val ts = e.optLong("ts")
            when (e.optString("type")) {
                "canal.creation" -> m[e.getString("hash")] = Chantier(
                    e.getString("hash"), fiches[e.getString("hash")]?.client ?: c.optString("client"),
                    fiches[e.getString("hash")]?.let { f -> listOf(f.equipements.joinToString(", "), f.motif) }.orEmpty()
                        .filter { it.isNotBlank() }.joinToString(" · "),
                    false, ts,
                )
                "canal.cloture" -> m.computeIfPresent(c.optString("canal")) { _, v -> v.copy(clos = true) }
                "canal.reouverture" -> m.computeIfPresent(c.optString("canal")) { _, v -> v.copy(clos = false) }
            }
            val canal = c.optString("canal")
            m.computeIfPresent(canal) { _, v -> v.copy(dernier = maxOf(v.dernier, ts)) }
        }
        return m.values.sortedWith(compareBy<Chantier> { it.clos }.thenByDescending { it.dernier })
    }

    /** Événements d'un chantier : sa création et tout ce qui le cite, plus les corrections de ses journées. */
    fun fil(canal: String): List<JSONObject> {
        val duCanal = evenements.filter {
            it.optString("hash") == canal || it.optJSONObject("corps")?.optString("canal") == canal
        }
        val hashes = duCanal.map { it.optString("hash") }.toSet()
        val creation = duCanal.firstOrNull()?.optLong("ts") ?: 0L
        return evenements.filter { e ->
            e in duCanal || (e.optString("type") == "membre.role" && e.optLong("ts") >= creation) || (e.optString("type") == "correction" && e.optJSONObject("corps")?.optString("ref") in hashes)
        }
    }

    fun nom(cle: String) = if (cle == moi) "Moi" else noms[cle] ?: "Appareil ${cle.take(6)}"
}

const val REFUS_DEJA_UN_NOEUD = "Ton entreprise a déjà un nœud."
