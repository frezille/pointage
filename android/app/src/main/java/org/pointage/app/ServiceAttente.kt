package org.pointage.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/** Choix du mode de notification en arrière-plan. */
object Arriere {
    /** PERIODIQUE : boîte à délai (ADR 0023), ni attente longue ni réveil, seulement la synchro de fond. */
    enum class Mode { COUPE, DIRECT, UNIFIEDPUSH, PERIODIQUE }

    private fun prefs(c: Context) = c.getSharedPreferences("pointage", Context.MODE_PRIVATE)

    /** Coupé sans boîte ou si l'interrupteur est éteint ; UnifiedPush si un distributeur est déjà là ; sinon direct. */
    fun mode(c: Context): Mode = when {
        !prefs(c).getBoolean("arriere_plan", true) || ouvrirAppareil(c).boite() == null -> Mode.COUPE
        delaiBoite(c) != null -> Mode.PERIODIQUE
        Reveil.distributeurPresent(c) -> Mode.UNIFIEDPUSH
        else -> Mode.DIRECT
    }

    /** Délai (s) que la boîte demande entre deux synchros, `null` si elle garde l'attente longue. */
    fun delaiBoite(c: Context): UInt? = runCatching { ouvrirAppareil(c).delaiBoite() }.getOrNull()

    /** Applique le mode : lance ou arrête le service, enregistre UnifiedPush au besoin. */
    fun appliquer(c: Context): Mode {
        val mode = mode(c)
        if (mode == Mode.DIRECT) demarrer(c) else c.stopService(Intent(c, ServiceAttente::class.java))
        if (mode == Mode.UNIFIEDPUSH) Reveil.activer(c) {}
        return mode
    }

    /** Refus du système (démarrage en arrière-plan interdit) : le garde WorkManager reste le filet. */
    fun demarrer(c: Context) {
        runCatching { ContextCompat.startForegroundService(c, Intent(c, ServiceAttente::class.java)) }
    }
}

/**
 * Service de premier plan (type remoteMessaging) : garde une requête longue ouverte sur la
 * boîte ; dès qu'un rang nouveau apparaît, synchronise puis notifie comme le fait UnifiedPush.
 */
class ServiceAttente : Service() {
    private val portee = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var boucle: Job? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val gestionnaire = getSystemService(NotificationManager::class.java)
        gestionnaire.createNotificationChannel(
            NotificationChannel("connexion", "Connexion", NotificationManager.IMPORTANCE_MIN),
        )
        val n = Notification.Builder(this, "connexion")
            .setSmallIcon(android.R.drawable.stat_notify_sync_noanim)
            .setContentText("Pointage : à l'écoute")
            .setOngoing(true)
            .build()
        ServiceCompat.startForeground(this, 2, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING)
        if (boucle?.isActive != true) boucle = portee.launch { ecouter() }
        return START_STICKY
    }

    override fun onDestroy() {
        portee.cancel()
        super.onDestroy()
    }

    /** Boucle d'attente ; une erreur réseau double la pause (5 s à 5 min). */
    private suspend fun ecouter() {
        val prefs = getSharedPreferences("pointage", Context.MODE_PRIVATE)
        var pause = 5_000L
        while (currentCoroutineContext().isActive) {
            if (!prefs.getBoolean("arriere_plan", true)) break
            try {
                val appareil = ouvrirAppareil(applicationContext)
                // Sans boîte, ou sans la clé qui l'ouvre : rien à écouter.
                if (appareil.boite() == null || appareil.idBoite() == null) break
                if (appareil.attendreBoite()) synchroniserEtNotifier(applicationContext)
                pause = 5_000L
                // Jamais de boucle serrée, même si le serveur répond sans attendre ; une boîte
                // à délai dit elle-même quand revenir.
                delay(maxOf(1_000L, (appareil.delaiBoite()?.toLong() ?: 0L) * 1_000L))
            } catch (e: Exception) {
                delay(pause)
                pause = minOf(pause * 2, 300_000L)
            }
        }
        stopSelf()
    }
}

/**
 * Après un redémarrage : relance l'écoute directe. Si le système refuse (démarrage de
 * service interdit), le garde WorkManager de 15 min reste planifié.
 */
class BootRecepteur : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
        if (Arriere.mode(context) == Arriere.Mode.DIRECT) Arriere.demarrer(context)
        if (Arriere.mode(context) != Arriere.Mode.COUPE) Synchro.planifier(context)
    }
}
