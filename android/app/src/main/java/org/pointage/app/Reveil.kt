package org.pointage.app

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage
import uniffi.pointage_ffi.Appareil

/**
 * Réveil par UnifiedPush, utilisé seulement si un distributeur est déjà installé. Le message reçu ne contient rien
 * d'utile : il sert seulement à lancer la synchro, puis le téléphone décide
 * lui-même de ce qu'il affiche.
 */
object Reveil {
    private const val INSTANCE = "default"
    private const val TACHE = "reveil"

    /** Vrai si un distributeur UnifiedPush est déjà installé sur le téléphone. */
    fun distributeurPresent(contexte: Context): Boolean =
        runCatching { UnifiedPush.getDistributors(contexte).isNotEmpty() }.getOrDefault(false)

    /**
     * Récupère la clé VAPID de la boîte puis s'enregistre auprès du distributeur.
     * `fin(false)` : aucun distributeur installé. Sans effet si aucune boîte n'est configurée.
     */
    fun activer(contexte: Context, fin: (Boolean) -> Unit) {
        val prefs = contexte.getSharedPreferences("pointage", Context.MODE_PRIVATE)
        val adresse = prefs.getString("boite", null) ?: return
        // Réseau : hors du fil principal.
        Thread {
            val vapid = runCatching {
                val appareil = Appareil.ouvrir(contexte.filesDir.path)
                Boite(adresse, appareil.idBoite() ?: return@Thread, appareil.jetonBoite() ?: return@Thread).cleVapid()
            }.getOrNull() ?: return@Thread
            // Plusieurs distributeurs : le choix par défaut du connecteur s'applique.
            UnifiedPush.tryUseCurrentOrDefaultDistributor(contexte) { reussi ->
                if (reussi) UnifiedPush.register(contexte, INSTANCE, null, vapid)
                fin(reussi)
            }
        }.start()
    }

    /** Lance la synchro et les notifications, à la suite de la précédente si elle tourne encore. */
    fun synchroniser(contexte: Context) {
        val requete = OneTimeWorkRequestBuilder<ReveilTravail>()
            .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
            .build()
        // REPLACE : un seul travail en attente ; la synchro lit tout ce qui est déjà déposé.
        WorkManager.getInstance(contexte).enqueueUniqueWork(TACHE, ExistingWorkPolicy.REPLACE, requete)
    }
}

/** Reçoit les événements du distributeur (le connecteur déchiffre le message). */
class PushRecepteur : PushService() {
    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        // Sans clés publiques, le nœud ne pourrait pas chiffrer : rien à enregistrer.
        val cles = endpoint.pubKeySet ?: return
        if (endpoint.temporary) return
        Thread {
            runCatching {
                val appareil = Appareil.ouvrir(applicationContext.filesDir.path)
                val prefs = applicationContext.getSharedPreferences("pointage", Context.MODE_PRIVATE)
                val adresse = prefs.getString("boite", null) ?: return@runCatching
                Boite(adresse, appareil.idBoite() ?: return@runCatching, appareil.jetonBoite() ?: return@runCatching)
                    .abonner(endpoint.url, cles.pubKey, cles.auth)
            }
        }.start()
    }

    override fun onMessage(message: PushMessage, instance: String) {
        Reveil.synchroniser(applicationContext)
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {}

    override fun onUnregistered(instance: String) {}
}

/** Synchro lancée par un réveil. */
class ReveilTravail(contexte: Context, params: WorkerParameters) : CoroutineWorker(contexte, params) {
    override suspend fun doWork(): Result = runCatching { synchroniserEtNotifier(applicationContext) }
        .fold({ Result.success() }, { Result.retry() })
}
