package org.pointage.app.ui

import android.content.Intent
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.BarcodeEncoder
import org.pointage.app.Etat
import org.pointage.app.InvitationEnCours
import org.pointage.app.Vue

/** Invitation ouverte dans le dialogue : une nouvelle, ou une invitation en cours dont le lien est connu. */
private data class Ouverte(val prenom: String, val role: String, val lien: String?)

/** Les membres de l'entreprise et les invitations en cours ; le responsable y invite de nouveaux appareils. */
@Composable
fun Equipe(etat: Etat) {
    val cf = couleursFil()
    var ouverte by remember { mutableStateOf<Ouverte?>(null) }
    val membres = remember(etat.evenements) { etat.appareil.membres().sortedBy { it.role == "noeud" } }
    val activite = remember(etat.evenements) { etat.derniereActivite() }
    val invitations = remember(etat.evenements) { etat.invitationsEnCours() }
    Scaffold(
        topBar = {
            BarreHaute("Équipe", "${etat.entreprise} · ${membres.size} membre${if (membres.size > 1) "s" else ""}", null, etat,
                engrenage = { etat.vue = Vue.Parametres(etat.vue) })
        },
        bottomBar = { BarreBasse(etat) },
        containerColor = cf.fond,
    ) { p ->
        LazyColumn(Modifier.padding(p)) {
            item { SectionTitre("Membres") }
            items(membres, key = { it.cle }) { m ->
                if (m.role == "noeud") {
                    LigneEquipe("N", true, "Nœud de l'entreprise", null, "Archive et relais", "relié", null)
                } else {
                    LigneEquipe(m.nom.take(1).uppercase(), false, m.nom, if (m.cle == etat.moi) " · vous" else null,
                        m.role.replaceFirstChar { it.uppercase() }, activite[m.cle]?.let { activite(it) }, null)
                }
            }
            if (invitations.isNotEmpty()) {
                item { SectionTitre("Invitations en cours") }
                items(invitations, key = { it.empreinte }) { i ->
                    val role = i.role.replaceFirstChar { it.uppercase() }
                    LigneEquipe((i.prenom ?: "I").take(1).uppercase(), true, i.prenom ?: "Invitation", null,
                        "$role · ${expireDans(i.expire)}", if (i.lien != null) "QR" else null,
                        i.lien?.let { { ouverte = Ouverte(i.prenom.orEmpty(), i.role, it) } })
                }
            }
            if (etat.role == "responsable") item {
                etat.message?.let { Text(it, Modifier.padding(16.dp, 12.dp, 16.dp, 0.dp), color = MaterialTheme.colorScheme.error, fontSize = 14.sp) }
                Button({ ouverte = Ouverte("", "technicien", null) }, Modifier.padding(16.dp, 14.dp, 16.dp, 16.dp).fillMaxWidth().height(48.dp),
                    shape = RoundedCornerShape(24.dp), colors = ButtonDefaults.buttonColors(containerColor = Orange, contentColor = Color.White)) {
                    Text("Inviter", fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
    ouverte?.let { o -> DialogueInvitation(etat, o) { ouverte = null } }
}

/** Ligne d'équipe : avatar de 40 dp, titre (suffixe gris), détail gris, texte gris à droite. */
@Composable
private fun LigneEquipe(
    initiale: String, neutre: Boolean, titre: String, suffixe: String?, detail: String, droite: String?, clic: (() -> Unit)?,
) {
    val cf = couleursFil()
    Row(
        Modifier.fillMaxWidth().then(if (clic != null) Modifier.clickable(onClick = clic) else Modifier)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(40.dp).background(if (neutre) cf.avatarNeutre else cf.avatar, CircleShape), contentAlignment = Alignment.Center) {
            Text(initiale, color = if (neutre) cf.initialeNeutre else cf.initiale, fontWeight = FontWeight.SemiBold)
        }
        Column(Modifier.weight(1f)) {
            Row {
                Text(titre, color = cf.texte, fontSize = 16.sp)
                suffixe?.let { Text(it, color = cf.gris, fontSize = 16.sp) }
            }
            Text(detail, color = cf.gris, fontSize = 13.sp)
        }
        droite?.let { Text(it, color = cf.gris, fontSize = 13.sp) }
    }
    HorizontalDivider(color = cf.trait)
}

@Composable
private fun DialogueInvitation(etat: Etat, depart: Ouverte, fermer: () -> Unit) {
    val cf = couleursFil()
    var prenom by remember { mutableStateOf(depart.prenom) }
    var role by remember { mutableStateOf(depart.role) }
    var lien by remember { mutableStateOf(depart.lien) }
    val contexte = LocalContext.current
    AlertDialog(
        onDismissRequest = fermer,
        containerColor = cf.feuille, titleContentColor = cf.texte, textContentColor = cf.texte,
        title = { Text("Inviter") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                val l = lien
                if (l == null) {
                    Champ(prenom, { prenom = it }, libelle = "Prénom")
                    for (r in listOf("technicien", "responsable")) {
                        Row(Modifier.selectable(role == r, onClick = { role = r }), verticalAlignment = Alignment.CenterVertically) {
                            RadioButton(role == r, { role = r }, colors = RadioButtonDefaults.colors(selectedColor = Orange, unselectedColor = cf.gris))
                            Text(r, color = cf.texte)
                        }
                    }
                } else {
                    Text(listOf(prenom.trim(), role).filter { it.isNotEmpty() }.joinToString(", ") + ", à usage unique.", color = cf.gris)
                    Text(l.substringAfter("rejoindre=").substringBefore('&'), color = cf.texte)
                    val qr = remember(l) { BarcodeEncoder().encodeBitmap(l, BarcodeFormat.QR_CODE, 600, 600).asImageBitmap() }
                    Image(qr, "QR", Modifier.fillMaxWidth().aspectRatio(1f))
                }
            }
        },
        confirmButton = {
            val l = lien
            if (l == null) {
                TextButton({ etat.inviter(role, prenom) { lien = it } }, enabled = prenom.isNotBlank() && !etat.occupe,
                    colors = ButtonDefaults.textButtonColors(contentColor = Orange, disabledContentColor = cf.gris)) { Text("Créer") }
            } else {
                TextButton({
                    val envoi = Intent(Intent.ACTION_SEND).setType("text/plain")
                        .putExtra(Intent.EXTRA_TEXT, "Salut ${prenom.trim()}, rejoins l'équipe : $l".replace("Salut , ", "Salut, "))
                    contexte.startActivity(Intent.createChooser(envoi, "Partager"))
                }, colors = ButtonDefaults.textButtonColors(contentColor = Orange)) { Text("Partager") }
            }
        },
        dismissButton = { TextButton(fermer, colors = ButtonDefaults.textButtonColors(contentColor = cf.gris)) { Text("Fermer") } },
    )
}
