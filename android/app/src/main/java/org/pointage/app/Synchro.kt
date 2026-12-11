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
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject
import uniffi.pointage_ffi.Appareil
import uniffi.pointage_ffi.Envoi

/** Échange avec le nœud, partagé par l'écran (Etat) et la synchro en arrière-plan. */
class Synchro(private val appareil: Appareil, private val prefs: SharedPreferences) {

    /** Envoie les événements propres non confirmés, puis reçoit la suite. Sans nœud : rien, sans erreur. */
    fun lancer() {
        val r = Reseau(prefs.getString("noeud", null) ?: return)
        val envoi = appareil.aEnvoyer()
        if (envoi.isNotEmpty()) {
            val rep = JSONObject(r.post("/api/evenements", lot(envoi)))
            val acquis = rep.optJSONArray("acquis") ?: JSONArray()
            for (i in 0 until acquis.length()) appareil.confirmer(acquis.getJSONObject(i).getString("hash"))
            if (rep.has("rejet")) error("Refusé par le nœud : ${rep.getString("rejet")}")
        }
        recevoir(r)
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
    override suspend fun doWork(): Result = runCatching {
        val prefs = applicationContext.getSharedPreferences("pointage", Context.MODE_PRIVATE)
        Synchro(Appareil.ouvrir(applicationContext.filesDir.path), prefs).lancer()
    }.fold({ Result.success() }, { Result.retry() })
}
