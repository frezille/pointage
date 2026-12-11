package org.pointage.app

import android.app.Application
import android.content.Context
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
import uniffi.pointage_ffi.Envoi
import uniffi.pointage_ffi.Journee

/** Écran affiché. Pas de bibliothèque de navigation : un état suffit. */
sealed interface Vue {
    data object Chantiers : Vue
    data object Semaine : Vue
    data object Equipe : Vue
    data class Fil(val canal: String) : Vue
    data class Saisie(val canal: String, val corrige: Journee? = null) : Vue
}

/** Un chantier, d'après les événements canal.* du journal. */
data class Chantier(val id: String, val client: String, val detail: String, val clos: Boolean, val dernier: Long)

class Etat(app: Application) : AndroidViewModel(app) {
    val appareil: Appareil = Appareil.ouvrir(app.filesDir.path)
    private val prefs = app.getSharedPreferences("pointage", Context.MODE_PRIVATE)

    var noeud by mutableStateOf(prefs.getString("noeud", null))
        private set
    var role by mutableStateOf(appareil.role())
        private set
    var entreprise by mutableStateOf(appareil.entreprise())
        private set
    var evenements by mutableStateOf<List<JSONObject>>(emptyList())
        private set
    var noms by mutableStateOf<Map<String, String>>(emptyMap())
        private set
    var message by mutableStateOf<String?>(null)
    var occupe by mutableStateOf(false)
        private set
    var vue by mutableStateOf<Vue>(Vue.Chantiers)

    val moi: String = appareil.clePublique()
    val membre get() = role != null

    init {
        // Adhésion interrompue : la genèse attendue est gardée dans les réglages.
        prefs.getString("entreprise_attendue", null)?.let { appareil.attendreEntreprise(it) }
        recharger()
        if (noeud != null) synchroniser()
    }

    private fun recharger() {
        val tab = JSONArray(appareil.evenementsJson())
        evenements = (0 until tab.length()).map { tab.getJSONObject(it) }
        noms = appareil.membres().associate { it.cle to it.nom }
        role = appareil.role()
        entreprise = appareil.entreprise()
    }

    private fun lancer(action: suspend () -> Unit) {
        if (occupe) return
        occupe = true
        viewModelScope.launch {
            try {
                action()
                message = null
            } catch (e: Exception) {
                message = e.message ?: "Erreur"
            } finally {
                withContext(Dispatchers.Main) { recharger() }
                occupe = false
            }
        }
    }

    /** Rejoindre : adhésion signée envoyée au nœud, puis réception de l'historique (ADR 0005). */
    fun rejoindre(lien: String, adresse: String, prenom: String) = lancer {
        withContext(Dispatchers.IO) {
            val inv = lireInvitation(lien)
            val base = adresse.ifBlank { inv.noeud ?: "" }.trim()
            require(base.isNotEmpty()) { "Adresse du nœud requise." }
            require(inv.code.isNotBlank()) { "Code d'invitation requis." }
            val r = Reseau(base)
            val id = inv.entreprise ?: JSONObject(r.get("/api/info")).optString("id_entreprise").ifEmpty { null }
            requireNotNull(id) { "Ce nœud n'a pas encore d'entreprise." }
            val adh = appareil.preparerAdhesion(inv.code, prenom)
            val rep = JSONObject(r.post("/api/evenements", lot(listOf(adh))))
            if (rep.has("rejet")) error(rep.getString("rejet"))
            appareil.attendreEntreprise(id)
            prefs.edit().putString("entreprise_attendue", id).putString("noeud", base).apply()
            recevoir(r)
            prefs.edit().remove("entreprise_attendue").apply()
            withContext(Dispatchers.Main) { noeud = base }
        }
    }

    fun synchroniser() = lancer { withContext(Dispatchers.IO) { synchro() } }

    private fun synchro() {
        val r = Reseau(noeud ?: return)
        val envoi = appareil.aEnvoyer()
        if (envoi.isNotEmpty()) {
            val rep = JSONObject(r.post("/api/evenements", lot(envoi)))
            val acquis = rep.optJSONArray("acquis") ?: JSONArray()
            for (i in 0 until acquis.length()) appareil.confirmer(acquis.getJSONObject(i).getString("hash"))
            if (rep.has("rejet")) error("Refusé par le nœud : ${rep.getString("rejet")}")
        }
        recevoir(r)
    }

    private fun recevoir(r: Reseau) {
        val depuis = prefs.getLong("rang", 0)
        val auth = appareil.enteteAuth("GET /api/evenements")
        val evs = JSONObject(r.get("/api/evenements?depuis=$depuis", mapOf("x-pointage-auth" to auth)))
            .getJSONArray("evenements")
        if (evs.length() == 0) return
        val lot = (0 until evs.length()).map { evs.getJSONObject(it) }
        appareil.recevoir(lot.map { Envoi(it.getString("charge"), it.getString("sig")) })
        prefs.edit().putLong("rang", lot.maxOf { it.getLong("rang") }).apply()
    }

    private fun lot(envois: List<Envoi>) = JSONArray(envois.map {
        JSONObject().put("charge", it.charge).put("sig", it.sig)
    }).toString()

    /** Signe et ajoute localement (hors ligne), puis tente la synchro. */
    fun emettre(type: String, corps: JSONObject, ensuite: () -> Unit = {}) = lancer {
        withContext(Dispatchers.IO) { appareil.emettre(type, corps.toString()) }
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

    /**
     * Invitation comme la PWA : seul le hash du code entre dans le journal, le code
     * ne circule que dans le lien, valable 72 h.
     */
    fun inviter(role: String, lien: (String) -> Unit) {
        val base = noeud
        val id = appareil.idEntreprise()
        if (base == null || id == null) {
            message = "Invitation impossible : nœud inconnu."
            return
        }
        val alphabet = "ABCDEFGHJKMNPQRSTUVWXYZ23456789"
        val hasard = java.security.SecureRandom()
        val code = (0 until 12).joinToString("") { i ->
            (if (i > 0 && i % 4 == 0) "-" else "") + alphabet[hasard.nextInt(alphabet.length)]
        }
        val empreinte = java.security.MessageDigest.getInstance("SHA-256").digest(code.toByteArray())
            .joinToString("") { "%02x".format(it) }
        val corps = JSONObject().put("code_hash", empreinte).put("role", role)
            .put("expire", System.currentTimeMillis() + 72 * 3_600_000L)
        emettre("invitation", corps) { lien("$base/#rejoindre=$code&e=$id&v=2") }
    }

    // ---------- état dérivé du journal ----------

    fun chantiers(): List<Chantier> {
        val m = linkedMapOf<String, Chantier>()
        for (e in evenements) {
            val c = e.optJSONObject("corps") ?: continue
            val ts = e.optLong("ts")
            when (e.optString("type")) {
                "canal.creation" -> m[e.getString("hash")] = Chantier(
                    e.getString("hash"), c.optString("client"),
                    listOf(c.optString("equipement"), c.optString("motif")).filter { it.isNotBlank() }.joinToString(" · "),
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
        return evenements.filter { e ->
            e in duCanal || (e.optString("type") == "correction" && e.optJSONObject("corps")?.optString("ref") in hashes)
        }
    }

    fun nom(cle: String) = if (cle == moi) "Moi" else noms[cle] ?: "Appareil ${cle.take(6)}"
}
