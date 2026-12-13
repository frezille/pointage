package org.pointage.app

import java.io.IOException
import java.net.HttpURLConnection
import java.net.URI

/** Accès HTTP au nœud, avec le client intégré d'Android (pas de bibliothèque). */
class Reseau(adresse: String, private val lectureMs: Int = 60_000) {
    private val base = adresse.trim().trimEnd('/')

    fun get(chemin: String, entetes: Map<String, String> = emptyMap()): String =
        appel("GET", chemin, null, entetes)

    fun post(chemin: String, corps: String): String =
        appel("POST", chemin, corps, mapOf("content-type" to "application/json"))

    /** Dépose un fichier (corps brut) ; le nœud en vérifie le SHA-256. */
    fun put(chemin: String, corps: ByteArray, entetes: Map<String, String>) {
        appelOctets("PUT", chemin, corps, entetes + ("content-type" to "application/octet-stream"))
    }

    fun getOctets(chemin: String, entetes: Map<String, String>): ByteArray =
        appelOctets("GET", chemin, null, entetes)

    /** Dépose des octets bruts (enveloppe de boîte) ; renvoie la réponse en texte. */
    fun postOctets(chemin: String, corps: ByteArray, entetes: Map<String, String>): String =
        appelOctets("POST", chemin, corps, entetes + ("content-type" to "application/octet-stream"))
            .toString(Charsets.UTF_8)

    private fun appel(methode: String, chemin: String, corps: String?, entetes: Map<String, String>): String =
        appelOctets(methode, chemin, corps?.toByteArray(), entetes).toString(Charsets.UTF_8)

    private fun appelOctets(methode: String, chemin: String, corps: ByteArray?, entetes: Map<String, String>): ByteArray {
        val c = URI("$base$chemin").toURL().openConnection() as HttpURLConnection
        try {
            c.requestMethod = methode
            c.connectTimeout = 10_000
            c.readTimeout = lectureMs
            // Une redirection vient d'un proxy d'authentification devant le nœud :
            // l'appli ne peut pas s'y connecter comme un navigateur.
            c.instanceFollowRedirects = false
            entetes.forEach { (k, v) -> c.setRequestProperty(k, v) }
            if (corps != null) {
                c.doOutput = true
                c.outputStream.use { it.write(corps) }
            }
            val code = c.responseCode
            if (code in 300..399) throw IOException("Le nœud demande une connexion (proxy) : utilise son adresse locale.")
            val octets = (if (code < 400) c.inputStream else c.errorStream)?.use { it.readBytes() } ?: ByteArray(0)
            if (code >= 400) throw IOException("Nœud : erreur $code ${octets.toString(Charsets.UTF_8).take(200)}")
            return octets
        } finally {
            c.disconnect()
        }
    }
}

/**
 * Lien d'invitation (ADR 0001, 0002, 0006) : https://hôte#rejoindre=CODE&e=ID&k=CLÉ&b=1&v=2
 * Après une rotation de clé (ADR 0014) : &k=CLÉ COURANTE&n=ÉPOQUE&k0=CLÉ D'ADRESSE.
 * Tout est dans le fragment (#), que le client HTTP ne transmet jamais au serveur :
 * la clé de l'entreprise (k, base64url sans padding) ne quitte pas les téléphones.
 * b=1 : l'hôte est une boîte aux lettres, pas un nœud.
 */
data class Invitation(
    val noeud: String?,
    val code: String,
    val entreprise: String?,
    val cle: ByteArray? = null,
    val boite: Boolean = false,
    /** Après une rotation (ADR 0014) : époque de `cle`, et clé d'époque 0 qui donne l'adresse de la boîte. */
    val epoque: Int = 0,
    val cleAdresse: ByteArray? = null,
)

fun cleEnBase64(cle: ByteArray): String = java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(cle)

fun lireInvitation(texte: String): Invitation {
    val t = texte.trim()
    val diese = t.indexOf('#')
    if (diese < 0) return Invitation(null, t, null)
    val params = t.substring(diese + 1).split('&').mapNotNull {
        val i = it.indexOf('=')
        if (i > 0) it.substring(0, i) to java.net.URLDecoder.decode(it.substring(i + 1), "UTF-8") else null
    }.toMap()
    val avant = t.substring(0, diese)
    val noeud = runCatching { URI(avant) }.getOrNull()?.let { u ->
        if (u.scheme == null || u.host == null) null
        else "${u.scheme}://${u.host}${if (u.port > 0) ":${u.port}" else ""}"
    }
    fun cle(nom: String) = params[nom]?.let { runCatching { java.util.Base64.getUrlDecoder().decode(it) }.getOrNull() }
        ?.takeIf { it.size == 32 }
    val epoque = params["n"]?.toIntOrNull()?.takeIf { it > 0 } ?: 0
    return Invitation(noeud, params["rejoindre"] ?: "", params["e"], cle("k"), params["b"] == "1", epoque, cle("k0"))
}

/** Client de la boîte aux lettres (ADR 0006) : dépôt et lecture d'enveloppes chiffrées. */
class Boite(adresse: String, private val id: String, private val jeton: String) {
    private val r = Reseau(adresse)
    private val rLongue = Reseau(adresse, 70_000)
    private val entetes get() = mapOf("x-pointage-jeton" to jeton)

    fun deposer(octets: ByteArray) {
        r.postOctets("/boite/$id", octets, entetes)
    }

    /** Enveloppes de rang supérieur à `depuis`, avec leur rang (hexadécimal côté serveur). */
    fun lire(depuis: Long): List<Pair<Long, ByteArray>> {
        val tab = org.json.JSONObject(r.get("/boite/$id?depuis=$depuis", entetes)).getJSONArray("enveloppes")
        return (0 until tab.length()).map {
            val e = tab.getJSONObject(it)
            e.getLong("rang") to e.getString("enveloppe").chunked(2).map { h -> h.toInt(16).toByte() }.toByteArray()
        }
    }

    /** Attente longue : rend le dernier rang dès qu'il dépasse `depuis`, ou inchangé après 50 s au plus. */
    fun attendre(depuis: Long): Long =
        org.json.JSONObject(rLongue.get("/boite/$id/attendre?depuis=$depuis", entetes)).getLong("rang")

    /** Clé publique VAPID de la boîte (base64url), route publique. */
    fun cleVapid(): String = org.json.JSONObject(r.get("/boite/vapid")).getString("cle")

    /** Abonne ce téléphone aux réveils : destination du distributeur et clés publiques de chiffrement. */
    fun abonner(endpoint: String, p256dh: String, auth: String) {
        val corps = org.json.JSONObject().put("endpoint", endpoint).put("p256dh", p256dh).put("auth", auth)
        r.postOctets("/boite/$id/abonnements", corps.toString().toByteArray(), entetes)
    }

    fun deposerFichier(nom: String, enveloppe: ByteArray) {
        r.put("/boite/$id/fichiers/$nom", enveloppe, entetes)
    }

    /** Enveloppe du fichier, ou null tant qu'il n'est pas déposé (404). Purgé par la boîte (410) : [FichierExpire]. */
    fun lireFichier(nom: String): ByteArray? = try {
        r.getOctets("/boite/$id/fichiers/$nom", entetes)
    } catch (e: IOException) {
        when {
            e.message?.startsWith("Nœud : erreur 404") == true -> null
            e.message?.startsWith("Nœud : erreur 410") == true -> throw FichierExpire()
            else -> throw e
        }
    }
}

/** La boîte a purgé ce fichier après sa durée de vie (ADR 0015) : inutile de le lui redemander. */
class FichierExpire : IOException("fichier expiré dans la boîte")

/** QR affiché par la console du nœud : pointage-console:1:<début de la clé du nœud>:<défi>. */
data class DefiConsole(val debutCle: String, val defi: String)

fun lireDefiConsole(texte: String): DefiConsole? {
    val p = texte.trim().split(':')
    if (p.size != 4 || p[0] != "pointage-console" || p[1] != "1") return null
    val hex = Regex("^[0-9a-f]{16,64}$")
    if (!hex.matches(p[2]) || !hex.matches(p[3])) return null
    return DefiConsole(p[2], p[3])
}

/** QR d'un nœud vierge (ADR 0010) : pointage-noeud:2:<code des logs>:<adresse du nœud>. */
data class QrRattachement(val code: String, val origine: String)

/** Le code lu dans les logs voyage dans le QR et revient au nœud avec le journal. */
fun lireRattachement(texte: String): QrRattachement? {
    val reste = texte.trim().removePrefix("pointage-noeud:2:").takeIf { it != texte.trim() } ?: return null
    val code = reste.substringBefore(':').takeIf { Regex("^[2-9A-HJ-NP-Z]{6}$").matches(it) } ?: return null
    val adresse = reste.substringAfter(':')
    val ok = Regex("^https://[A-Za-z0-9.\\-:\\[\\]]+$").matches(adresse) ||
        Regex("^http://(localhost|127\\.0\\.0\\.1)(:[0-9]+)?$").matches(adresse)
    return QrRattachement(code, adresse).takeIf { ok }
}

/** Navigateur qui a demandé la connexion à la console, lu sur le nœud avant d'ouvrir. */
data class ProvenanceConsole(val appareil: String, val ip: String?, val ageMs: Long)

/** Message lisible d'une erreur du nœud : le champ « erreur » de sa réponse JSON. */
fun erreurNoeud(message: String?): String {
    val json = message?.substringAfter('{', "")?.let { "{$it" } ?: return "Nœud injoignable"
    return runCatching { org.json.JSONObject(json).getString("erreur") }.getOrNull()
        ?.replaceFirstChar { it.uppercase() } ?: message
}
