package org.pointage.app

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import uniffi.pointage_ffi.Appareil

/** Événements qui méritent une notification quand ils viennent d'un autre auteur. */
private val TYPES_NOTIFIES = setOf("message.texte", "message.photo", "pointage.journee")

/** Événements du journal, tels que Kotlin les lit (type, auteur, corps, hash). */
fun evenements(appareil: Appareil): List<JSONObject> {
    val tab = JSONArray(appareil.evenementsJson())
    return (0 until tab.length()).map { tab.getJSONObject(it) }
}

/**
 * Événements arrivés pendant la synchro (absents de `avant`) et signés par d'autres que moi.
 * Fonction pure : le même calcul sert aux tests.
 */
fun nouveauxDesAutres(avant: Set<String>, apres: List<JSONObject>, moi: String): List<JSONObject> =
    apres.filter {
        it.optString("hash") !in avant && it.optString("type") in TYPES_NOTIFIES && it.optString("auteur") != moi
    }

/**
 * Synchronise, puis notifie ce qui est arrivé. Jamais de notification pour mes propres
 * événements, ni au premier chargement (journal vide avant), ni si l'appli est visible.
 */
fun synchroniserEtNotifier(contexte: Context) {
    val prefs = contexte.getSharedPreferences("pointage", Context.MODE_PRIVATE)
    val appareil = Appareil.ouvrir(contexte.filesDir.path)
    val avant = evenements(appareil).map { it.optString("hash") }.toSet()
    Synchro(appareil, prefs, dossierFichiers(contexte)) { reseauLibre(contexte) }.lancer()
    if (avant.isEmpty() || Notifications.premierPlan) return
    val nouveaux = nouveauxDesAutres(avant, evenements(appareil), appareil.clePublique())
    if (nouveaux.isNotEmpty()) Notifications.afficher(contexte, appareil, nouveaux)
}

object Notifications {
    // Android ne change pas l'importance d'un canal existant : nouvel id, l'ancien est supprimé.
    private const val CANAL = "messages_v2"
    private const val ANCIEN_CANAL = "messages"
    private const val NOTIFICATION = 1

    /** Vrai tant que l'écran est visible : il synchronise lui-même, une notification ferait doublon. */
    @Volatile
    var premierPlan = false

    private fun autorisees(c: Context) =
        Build.VERSION.SDK_INT < 33 ||
            c.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    /** Titre = nom du chantier, texte = aperçu ; un seul résumé s'il y a plusieurs événements. */
    fun afficher(c: Context, appareil: Appareil, nouveaux: List<JSONObject>) {
        if (!autorisees(c)) return
        val gestionnaire = c.getSystemService(NotificationManager::class.java)
        gestionnaire.deleteNotificationChannel(ANCIEN_CANAL)
        // Importance haute : bandeau en haut de l'écran, son et vibration.
        gestionnaire.createNotificationChannel(
            NotificationChannel(CANAL, "Messages", NotificationManager.IMPORTANCE_HIGH).apply {
                enableVibration(true)
                vibrationPattern = longArrayOf(0, 250, 150, 250)
            },
        )
        val tous = evenements(appareil)
        val noms = appareil.membres().associate { it.cle to it.nom }
        val (titre, texte) = if (nouveaux.size == 1) {
            val e = nouveaux[0]
            nomChantier(tous, e) to apercu(e, noms)
        } else {
            val chantiers = nouveaux.map { nomChantier(tous, it) }.distinct()
            (if (chantiers.size == 1) chantiers[0] else "Pointage") to "${nouveaux.size} nouveautés"
        }
        // Un seul chantier concerné : l'appui ouvre directement son fil.
        val canaux = nouveaux.mapNotNull { it.optJSONObject("corps")?.optString("canal")?.ifBlank { null } }.distinct()
        val intention = Intent(c, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
        if (canaux.size == 1) intention.putExtra(MainActivity.CANAL, canaux[0])
        val ouvrir = PendingIntent.getActivity(
            c, canaux.singleOrNull()?.hashCode() ?: 0, intention, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = android.app.Notification.Builder(c, CANAL)
            .setSmallIcon(android.R.drawable.stat_notify_chat)
            .setContentTitle(titre)
            .setContentText(texte)
            .setContentIntent(ouvrir)
            .setAutoCancel(true)
            .build()
        gestionnaire.notify(NOTIFICATION, n)
    }

    /** Le client du chantier (événement canal.creation dont le hash est le canal). */
    private fun nomChantier(tous: List<JSONObject>, e: JSONObject): String {
        val canal = e.optJSONObject("corps")?.optString("canal")
        val creation = tous.firstOrNull { it.optString("hash") == canal && it.optString("type") == "canal.creation" }
        return creation?.optJSONObject("corps")?.optString("client")?.ifBlank { null } ?: "Pointage"
    }

    private fun apercu(e: JSONObject, noms: Map<String, String>): String = when (e.optString("type")) {
        "message.texte" -> e.optJSONObject("corps")?.optString("texte").orEmpty().take(80)
        "message.photo" -> "Photo"
        else -> "Pointage de ${noms[e.optString("auteur")] ?: "l'équipe"}"
    }
}
