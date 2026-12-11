package org.pointage.app

import java.io.IOException
import java.net.HttpURLConnection
import java.net.URI

/** Accès HTTP au nœud, avec le client intégré d'Android (pas de bibliothèque). */
class Reseau(adresse: String) {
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

    private fun appel(methode: String, chemin: String, corps: String?, entetes: Map<String, String>): String =
        appelOctets(methode, chemin, corps?.toByteArray(), entetes).toString(Charsets.UTF_8)

    private fun appelOctets(methode: String, chemin: String, corps: ByteArray?, entetes: Map<String, String>): ByteArray {
        val c = URI("$base$chemin").toURL().openConnection() as HttpURLConnection
        try {
            c.requestMethod = methode
            c.connectTimeout = 10_000
            c.readTimeout = 60_000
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

/** Lien d'invitation (ADR 0001, 0002) : https://hôte#rejoindre=CODE&e=ID&v=2 */
data class Invitation(val noeud: String?, val code: String, val entreprise: String?)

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
    return Invitation(noeud, params["rejoindre"] ?: "", params["e"])
}
