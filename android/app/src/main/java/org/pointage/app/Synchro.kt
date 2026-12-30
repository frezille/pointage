package org.pointage.app

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.io.File
import java.util.concurrent.TimeUnit

/**
 * Tâches de fond de la synchro. La synchro elle-même (nœud, boîte, photos) est dans le
 * cœur (`Appareil.synchroniser`, ADR 0017) ; Android ne fournit que le moment où la lancer.
 */
object Synchro {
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

/** Dossier des photos de l'appareil : filesDir/fichiers/<sha256>, le même que celui du cœur. */
fun dossierFichiers(contexte: Context) = File(contexte.filesDir, "fichiers")

fun sha256(octets: ByteArray): String =
    java.security.MessageDigest.getInstance("SHA-256").digest(octets).joinToString("") { "%02x".format(it) }
