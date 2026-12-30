package org.pointage.app

import android.content.Context
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URI
import uniffi.pointage_ffi.AnciensReglages
import uniffi.pointage_ffi.Appareil
import uniffi.pointage_ffi.ErreurPointage
import uniffi.pointage_ffi.Reponse
import uniffi.pointage_ffi.Requete
import uniffi.pointage_ffi.Transport

/**
 * Transport HTTP d'Android (ADR 0017) : le cœur construit la requête et lit la réponse,
 * ce client intégré ne fait que la porter, avec les certificats, le proxy et le VPN du
 * téléphone. Aucune redirection n'est suivie : le cœur l'interprète (proxy d'authentification).
 */
object TransportAndroid : Transport {
    override fun envoyer(requete: Requete): Reponse {
        val c = try {
            URI(requete.url).toURL().openConnection() as HttpURLConnection
        } catch (e: Exception) {
            throw ErreurPointage.Refus("Adresse invalide : ${requete.url}")
        }
        try {
            c.requestMethod = requete.methode
            c.connectTimeout = 10_000
            c.readTimeout = requete.delaiMs.toInt()
            c.instanceFollowRedirects = false
            requete.entetes.forEach { (k, v) -> c.setRequestProperty(k, v) }
            requete.corps?.let { corps ->
                c.doOutput = true
                c.outputStream.use { it.write(corps) }
            }
            val code = c.responseCode
            val flux = if (code < 400) c.inputStream else c.errorStream
            // Noms en minuscules ; la ligne d'état (clé nulle) n'est pas un en-tête.
            val entetes = c.headerFields
                .mapNotNull { (nom, valeurs) -> nom?.let { it.lowercase() to valeurs.last() } }
                .toMap()
            return Reponse(code.toUShort(), flux?.use { it.readBytes() } ?: ByteArray(0), entetes)
        } catch (e: IOException) {
            throw ErreurPointage.Refus("Serveur injoignable : ${e.message ?: e.javaClass.simpleName}")
        } finally {
            c.disconnect()
        }
    }
}

/**
 * Ouvre le journal de l'appareil. La première fois après la mise à jour qui a fait passer
 * les réglages de synchro dans le cœur (ADR 0017), ceux des préférences y sont repris ;
 * ensuite le cœur fait foi et ignore cette reprise.
 */
fun ouvrirAppareil(contexte: Context): Appareil {
    val appareil = Appareil.ouvrir(contexte.filesDir.path, TransportAndroid)
    val p = contexte.getSharedPreferences("pointage", Context.MODE_PRIVATE)
    appareil.reprendreReglages(
        AnciensReglages(
            noeud = p.getString("noeud", null),
            boite = p.getString("boite", null),
            rang = p.getLong("rang", 0),
            rangBoite = p.getLong("rang_boite", 0),
            derniereSynchro = p.getLong("derniere_synchro", 0),
            entrepriseAttendue = p.getString("entreprise_attendue", null),
            photosBoite = p.getStringSet("photos_boite", emptySet())!!.toList(),
            photosExpireesBoite = p.getStringSet("photos_expirees_boite", emptySet())!!.toList(),
        ),
    )
    return appareil
}
