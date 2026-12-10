package org.pointage.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.pointage.app.Etat
import org.pointage.app.lireInvitation

/** Rejoindre l'entreprise avec un lien d'invitation (ou un code et l'adresse du nœud). */
@Composable
fun Accueil(etat: Etat) {
    var lien by rememberSaveable { mutableStateOf("") }
    var adresse by rememberSaveable { mutableStateOf("") }
    var prenom by rememberSaveable { mutableStateOf("") }
    val duLien = lireInvitation(lien).noeud
    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.safeDrawingPadding().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text("Pointage", style = MaterialTheme.typography.headlineMedium)
            Text("Colle le lien d'invitation reçu du responsable, ou tape le code.")
            OutlinedTextField(lien, { lien = it }, Modifier.fillMaxWidth(), label = { Text("Lien ou code d'invitation") })
            OutlinedTextField(
                adresse, { adresse = it }, Modifier.fillMaxWidth(),
                label = { Text("Adresse du nœud") },
                placeholder = { Text(duLien ?: "https://exemple.fr") },
                supportingText = { Text(if (duLien != null) "Vide : celle du lien." else "Requise avec un code seul.") },
            )
            OutlinedTextField(prenom, { prenom = it }, Modifier.fillMaxWidth(), label = { Text("Ton prénom") })
            etat.message?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Button(
                onClick = { etat.rejoindre(lien, adresse, prenom) },
                enabled = !etat.occupe && lien.isNotBlank() && prenom.isNotBlank(),
                modifier = Modifier.fillMaxWidth().height(56.dp),
            ) { Text(if (etat.occupe) "Connexion…" else "Rejoindre") }
        }
    }
}
