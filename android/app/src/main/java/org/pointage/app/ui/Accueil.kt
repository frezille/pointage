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
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import org.pointage.app.Etat
import org.pointage.app.lireInvitation

/** Premier écran : créer l'entreprise sur cet appareil, ou rejoindre celle d'un nœud. */
@Composable
fun Accueil(etat: Etat) {
    var choix by rememberSaveable { mutableStateOf("") }
    when (choix) {
        "creer" -> Creer(etat) { choix = "" }
        "rejoindre" -> Rejoindre(etat) { choix = "" }
        else -> Surface(Modifier.fillMaxSize()) {
            Column(
                Modifier.safeDrawingPadding().padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Text("Pointage", style = MaterialTheme.typography.headlineMedium)
                Button({ choix = "creer" }, Modifier.fillMaxWidth().height(56.dp)) { Text("Créer") }
                OutlinedButton({ choix = "rejoindre" }, Modifier.fillMaxWidth().height(56.dp)) { Text("Rejoindre") }
            }
        }
    }
}

/** Mode autonome : aucun nœud requis, il se relie plus tard depuis l'onglet Équipe. */
@Composable
private fun Creer(etat: Etat, retour: () -> Unit) {
    var entreprise by rememberSaveable { mutableStateOf("") }
    var prenom by rememberSaveable { mutableStateOf("") }
    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.safeDrawingPadding().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text("Créer", style = MaterialTheme.typography.headlineMedium)
            OutlinedTextField(entreprise, { entreprise = it }, Modifier.fillMaxWidth(), label = { Text("Entreprise") })
            OutlinedTextField(prenom, { prenom = it }, Modifier.fillMaxWidth(), label = { Text("Ton prénom") })
            etat.message?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Button(
                onClick = { etat.creer(entreprise, prenom) },
                enabled = !etat.occupe && entreprise.isNotBlank() && prenom.isNotBlank(),
                modifier = Modifier.fillMaxWidth().height(56.dp),
            ) { Text("Créer") }
            TextButton(retour) { Text("Retour") }
        }
    }
}

/** Rejoindre l'entreprise avec un lien d'invitation (ou un code et l'adresse du nœud). */
@Composable
private fun Rejoindre(etat: Etat, retour: () -> Unit) {
    var lien by rememberSaveable { mutableStateOf("") }
    val scan = rememberLauncherForActivityResult(ScanContract()) { r -> r.contents?.let { lien = it } }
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
            OutlinedButton(
                { scan.launch(ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setBeepEnabled(false).setOrientationLocked(false)) },
                Modifier.fillMaxWidth(),
            ) { Text("Scanner") }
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
            TextButton(retour) { Text("Retour") }
        }
    }
}
