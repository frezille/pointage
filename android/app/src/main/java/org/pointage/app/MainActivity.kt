package org.pointage.app

import android.Manifest
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.snapshotFlow
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.pointage.app.ui.Appli

class MainActivity : ComponentActivity() {
    private val etat: Etat by viewModels()

    /** Permission d'afficher les notifications ; le refus n'est pas une erreur (la synchro continue). */
    private val permission = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    override fun onStart() {
        super.onStart()
        Notifications.premierPlan = true
    }

    override fun onStop() {
        Notifications.premierPlan = false
        super.onStop()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Crée le ViewModel ici, hors de tout snapshot Compose : son init écrit des
        // états, ce qui plante s'il est créé dans le bloc en lecture seule d'un snapshotFlow.
        val etat = this.etat
        enableEdgeToEdge()
        setContent { Appli(etat) }
        lifecycleScope.launch {
            snapshotFlow { etat.demandeNotifications }.collect { demande ->
                if (!demande) return@collect
                etat.demandeNotifications = false
                permission.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
        // Appli visible : synchro tout de suite (retour au premier plan compris), puis
        // toutes les 10 s sur un fil ouvert, 30 s ailleurs. En fond, WorkManager prend le relais.
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    etat.synchroDiscrete()
                    delay(if (etat.vue is Vue.Fil) 10_000L else 30_000L)
                }
            }
        }
    }
}
