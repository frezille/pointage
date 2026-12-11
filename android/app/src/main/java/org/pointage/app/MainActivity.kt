package org.pointage.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.pointage.app.ui.Appli

class MainActivity : ComponentActivity() {
    private val etat: Etat by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent { Appli(etat) }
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
