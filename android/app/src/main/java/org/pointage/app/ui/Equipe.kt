package org.pointage.app.ui

import android.content.Intent
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Switch
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.BarcodeEncoder
import org.pointage.app.Arriere
import org.pointage.app.Etat

/** Les membres de l'entreprise ; le responsable y invite de nouveaux appareils. */
@Composable
fun Equipe(etat: Etat) {
    var invitation by remember { mutableStateOf(false) }
    var lien by remember { mutableStateOf<String?>(null) }
    val membres = etat.appareil.membres()
    Scaffold(
        topBar = { BarreHaute("Équipe", etat.entreprise, null, etat) },
        bottomBar = { BarreBasse(etat) },
    ) { p ->
        Column(Modifier.padding(p).padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (etat.role == "responsable") {
                Button({ invitation = true }, Modifier.fillMaxWidth(),
                    colors = ButtonDefaults.buttonColors(containerColor = Cobalt, contentColor = Color.White)) {
                    Text("Inviter")
                }
                SectionNoeud(etat)
                SectionBoite(etat)
            }
            if (etat.boite != null) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically) {
                    Column {
                        Text("Notifications en arrière-plan")
                        val etatNotif = when (etat.notifications) {
                            Arriere.Mode.DIRECT -> "directes"
                            Arriere.Mode.UNIFIEDPUSH -> "UnifiedPush"
                            else -> "coupées"
                        }
                        Text("Notifications : $etatNotif", style = MaterialTheme.typography.bodySmall)
                    }
                    Switch(etat.arrierePlan, { etat.reglerArrierePlan(it) })
                }
            }
            val attente = etat.appareil.enAttente().toInt()
            if (attente > 0) Text("$attente en attente", style = MaterialTheme.typography.bodySmall)
            LazyColumn {
                items(membres, key = { it.cle }) { m ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 10.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text(if (m.cle == etat.moi) "${m.nom} (moi)" else m.nom)
                        Text(m.role)
                    }
                    HorizontalDivider()
                }
            }
        }
    }
    if (invitation) DialogueInvitation(etat, lien, { lien = it }) { invitation = false; lien = null }
}

/** Boîte aux lettres chiffrée (ADR 0006) : synchro sans nœud, le serveur ne lit rien. */
@Composable
private fun SectionBoite(etat: Etat) {
    var adresse by remember { mutableStateOf(etat.boite ?: "") }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("Boîte aux lettres")
        OutlinedTextField(
            adresse, { adresse = it }, Modifier.fillMaxWidth(), singleLine = true,
            label = { Text("Adresse de la boîte") }, placeholder = { Text("https://exemple.fr") },
        )
        OutlinedButton({ etat.reglerBoite(adresse) }, Modifier.fillMaxWidth(), enabled = !etat.occupe) {
            Text("Enregistrer")
        }
    }
}

/** Relier un nœud : son code d'invitation (POINTAGE_INVITATION) et son adresse. */
@Composable
private fun SectionNoeud(etat: Etat) {
    var code by remember { mutableStateOf<String?>(null) }
    var adresse by remember { mutableStateOf(etat.noeud ?: "") }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("Nœud")
        OutlinedButton({ etat.inviterNoeud { code = it } }, Modifier.fillMaxWidth(), enabled = !etat.occupe) {
            Text("Inviter le nœud")
        }
        code?.let { Text("POINTAGE_INVITATION=$it") }
        OutlinedTextField(
            adresse, { adresse = it }, Modifier.fillMaxWidth(), singleLine = true,
            label = { Text("Adresse du nœud") }, placeholder = { Text("https://exemple.fr") },
        )
        OutlinedButton({ etat.reglerNoeud(adresse) }, Modifier.fillMaxWidth(), enabled = !etat.occupe) {
            Text("Enregistrer")
        }
        etat.message?.let { Text(it, color = MaterialTheme.colorScheme.error) }
    }
}

@Composable
private fun DialogueInvitation(etat: Etat, lien: String?, recu: (String) -> Unit, fermer: () -> Unit) {
    var prenom by remember { mutableStateOf("") }
    var role by remember { mutableStateOf("technicien") }
    val contexte = LocalContext.current
    AlertDialog(
        onDismissRequest = fermer,
        title = { Text("Inviter") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (lien == null) {
                    OutlinedTextField(prenom, { prenom = it }, label = { Text("Prénom") }, singleLine = true)
                    for (r in listOf("technicien", "responsable")) {
                        Row(Modifier.selectable(role == r, onClick = { role = r }), verticalAlignment = Alignment.CenterVertically) {
                            RadioButton(role == r, { role = r })
                            Text(r)
                        }
                    }
                } else {
                    Text("${prenom.trim()}, $role, valable 72 h.")
                    Text(lien.substringAfter("rejoindre=").substringBefore('&'))
                    val qr = remember(lien) {
                        BarcodeEncoder().encodeBitmap(lien, BarcodeFormat.QR_CODE, 600, 600).asImageBitmap()
                    }
                    Image(qr, "QR", Modifier.fillMaxWidth().aspectRatio(1f))
                }
            }
        },
        confirmButton = {
            if (lien == null) {
                TextButton({ etat.inviter(role, recu) }, enabled = prenom.isNotBlank() && !etat.occupe) { Text("Créer") }
            } else {
                TextButton({
                    val envoi = Intent(Intent.ACTION_SEND).setType("text/plain")
                        .putExtra(Intent.EXTRA_TEXT, "Salut ${prenom.trim()}, rejoins l'équipe : $lien")
                    contexte.startActivity(Intent.createChooser(envoi, "Partager"))
                }) { Text("Partager") }
            }
        },
        dismissButton = { TextButton(fermer) { Text("Fermer") } },
    )
}
