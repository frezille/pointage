@file:OptIn(ExperimentalMaterial3Api::class)

package org.pointage.app.ui

import android.content.Intent
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.BarcodeEncoder
import org.pointage.app.Etat
import org.pointage.app.InvitationEnCours
import org.pointage.app.Vue
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** Feuille du bas ouverte sur l'écran Équipe. */
private sealed interface Feuille {
    data class Invitation(val lien: String, val empreinte: String?) : Feuille
    data class Annulation(val empreinte: String, val expire: Long) : Feuille
    data class Role(val cle: String, val nom: String, val role: String, val depuis: Long) : Feuille
    data class Noeud(val cle: String, val depuis: Long) : Feuille
    /** Confirmation du retrait (ADR 0013) ; `noeud` : c'est le nœud qu'on retire. */
    data class Retrait(val cle: String, val nom: String, val noeud: Boolean) : Feuille
}

/** Les membres de l'entreprise et les invitations en cours ; le responsable invite et change les rôles. */
@Composable
fun Equipe(etat: Etat) {
    val cf = couleursFil()
    var feuille by remember { mutableStateOf<Feuille?>(null) }
    val tous = remember(etat.evenements) { etat.appareil.membres() }
    val membres = tous.filter { it.retireLe == null }.sortedBy { it.role == "noeud" }
    val retires = tous.filter { it.retireLe != null }
    val activite = remember(etat.evenements) { etat.derniereActivite() }
    val invitations = remember(etat.evenements) { etat.invitationsEnCours() }
    val responsable = etat.role == "responsable"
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
                    val clic = if (responsable) { { etat.message = null; feuille = Feuille.Noeud(m.cle, m.depuis) } } else null
                    LigneEquipe("N", true, "Nœud de l'entreprise", null, "Archive et relais", "relié", clic)
                } else {
                    val clic = if (responsable && m.cle != etat.moi) {
                        { etat.message = null; feuille = Feuille.Role(m.cle, m.nom, m.role, m.depuis) }
                    } else null
                    LigneEquipe(m.nom.take(1).uppercase(), false, m.nom, if (m.cle == etat.moi) " · vous" else null,
                        m.role.replaceFirstChar { it.uppercase() }, activite[m.cle]?.let { activite(it) }, clic)
                }
            }
            if (retires.isNotEmpty()) {
                item { SectionTitre("Retirés") }
                items(retires, key = { it.cle }) { m ->
                    val nom = if (m.roleAvant == "noeud") "Nœud de l'entreprise" else m.nom
                    LigneEquipe(nom.take(1).uppercase(), true, nom, null, "Retiré le ${dateCourte(m.retireLe!!)}", null, null, grise = true)
                }
            }
            if (invitations.isNotEmpty()) {
                item { SectionTitre("Invitations en cours") }
                items(invitations, key = { it.empreinte }) { i ->
                    LigneEquipe("+", true, "Invitation", null, expireDans(i.expire), if (i.lien != null) "QR" else null,
                        i.lien?.let { { feuille = Feuille.Invitation(it, i.empreinte) } },
                        if (responsable) { { etat.message = null; feuille = Feuille.Annulation(i.empreinte, i.expire) } } else null)
                }
            }
            if (responsable) item {
                if (feuille == null) etat.message?.let { Text(it, Modifier.padding(16.dp, 12.dp, 16.dp, 0.dp), color = MaterialTheme.colorScheme.error, fontSize = 14.sp) }
                Button({ etat.inviter { lien, empreinte -> feuille = Feuille.Invitation(lien, empreinte) } }, Modifier.padding(16.dp, 14.dp, 16.dp, 16.dp).fillMaxWidth().height(48.dp),
                    enabled = !etat.occupe,
                    shape = RoundedCornerShape(24.dp), colors = ButtonDefaults.buttonColors(containerColor = Orange, contentColor = Color.White)) {
                    Text("Inviter", fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
    feuille?.let { f ->
        ModalBottomSheet(
            onDismissRequest = { feuille = null }, containerColor = cf.feuille,
            dragHandle = {
                Box(Modifier.padding(top = 10.dp, bottom = 12.dp).size(36.dp, 4.dp).background(cf.interrupteurOff, RoundedCornerShape(2.dp)))
            },
        ) {
            Column(Modifier.navigationBarsPadding().padding(start = 16.dp, end = 16.dp, bottom = 18.dp)) {
                when (f) {
                    is Feuille.Invitation -> ContenuInvitation(etat, f) { feuille = null }
                    is Feuille.Annulation -> ContenuAnnulation(etat, f) { feuille = null }
                    is Feuille.Role -> ContenuRole(etat, f, { feuille = Feuille.Retrait(f.cle, f.nom, false) }) { feuille = null }
                    is Feuille.Noeud -> ContenuNoeud(f, { feuille = Feuille.Retrait(f.cle, "le nœud", true) }) { feuille = null }
                    is Feuille.Retrait -> ContenuRetrait(etat, f) { feuille = null }
                }
            }
        }
    }
}

/** Ligne d'équipe : avatar de 40 dp, titre (suffixe gris), détail gris, texte gris à droite. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun LigneEquipe(
    initiale: String, neutre: Boolean, titre: String, suffixe: String?, detail: String, droite: String?, clic: (() -> Unit)?,
    appuiLong: (() -> Unit)? = null, grise: Boolean = false,
) {
    val cf = couleursFil()
    Row(
        Modifier.fillMaxWidth()
            .then(if (clic != null || appuiLong != null) Modifier.combinedClickable(onLongClick = appuiLong, onClick = { clic?.invoke() }) else Modifier)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(40.dp).background(if (neutre) cf.avatarNeutre else cf.avatar, CircleShape), contentAlignment = Alignment.Center) {
            Text(initiale, color = if (neutre) cf.initialeNeutre else cf.initiale, fontWeight = FontWeight.SemiBold)
        }
        Column(Modifier.weight(1f)) {
            Row {
                Text(titre, color = if (grise) cf.gris else cf.texte, fontSize = 16.sp)
                suffixe?.let { Text(it, color = cf.gris, fontSize = 16.sp) }
            }
            Text(detail, color = cf.gris, fontSize = 13.sp)
        }
        droite?.let { Text(it, color = cf.gris, fontSize = 13.sp) }
    }
    HorizontalDivider(color = cf.trait)
}

/** Bouton « Fermer » commun aux deux feuilles. */
@Composable
private fun BoutonFermer(fermer: () -> Unit) {
    val cf = couleursFil()
    Button(fermer, Modifier.fillMaxWidth().height(44.dp), shape = RoundedCornerShape(22.dp),
        colors = ButtonDefaults.buttonColors(containerColor = cf.champ, contentColor = cf.texte)) { Text("Fermer", fontSize = 15.sp) }
}

/** QR de l'invitation, code lisible, partage du lien. */
@Composable
private fun ColumnScope.ContenuInvitation(etat: Etat, f: Feuille.Invitation, fermer: () -> Unit) {
    val lien = f.lien
    val cf = couleursFil()
    val contexte = LocalContext.current
    val qr = remember(lien) { BarcodeEncoder().encodeBitmap(lien, BarcodeFormat.QR_CODE, 600, 600).asImageBitmap() }
    Image(qr, "QR", Modifier.align(Alignment.CenterHorizontally).padding(top = 6.dp, bottom = 12.dp).size(220.dp)
        .clip(RoundedCornerShape(14.dp)).background(Color.White).padding(12.dp))
    Text(lien.substringAfter("rejoindre=").substringBefore('&'), Modifier.fillMaxWidth(), color = cf.texte, fontSize = 20.sp,
        fontWeight = FontWeight.SemiBold, fontFamily = FontFamily.Monospace, letterSpacing = 2.sp, textAlign = TextAlign.Center)
    Text("À scanner avec Pointage · valable 72 h · arrive technicien", Modifier.fillMaxWidth().padding(top = 4.dp, bottom = 14.dp),
        color = cf.gris, fontSize = 13.sp, textAlign = TextAlign.Center)
    Button({
        val envoi = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "Rejoins l'équipe : $lien")
        contexte.startActivity(Intent.createChooser(envoi, "Partager"))
    }, Modifier.fillMaxWidth().height(48.dp), shape = RoundedCornerShape(24.dp),
        colors = ButtonDefaults.buttonColors(containerColor = Orange, contentColor = Color.White)) {
        Text("Partager le lien", fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
    }
    if (f.empreinte != null && etat.role == "responsable") BoutonAnnuler(etat, f.empreinte, fermer)
    Box(Modifier.height(8.dp))
    BoutonFermer(fermer)
}

/** « Annuler l'invitation » en texte orange ; le cœur refuse si l'invitation a déjà servi. */
@Composable
private fun BoutonAnnuler(etat: Etat, empreinte: String, fermer: () -> Unit) {
    Text("Annuler l'invitation", Modifier.fillMaxWidth().clickable(enabled = !etat.occupe) { etat.annulerInvitation(empreinte, fermer) }
        .padding(vertical = 14.dp), color = Orange, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
    etat.message?.let { Text(it, Modifier.fillMaxWidth(), color = MaterialTheme.colorScheme.error, fontSize = 13.sp, textAlign = TextAlign.Center) }
}

/** Feuille d'un appui long sur une invitation en cours. */
@Composable
private fun ContenuAnnulation(etat: Etat, f: Feuille.Annulation, fermer: () -> Unit) {
    val cf = couleursFil()
    Text("Invitation", color = cf.texte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    Text(expireDans(f.expire), Modifier.padding(bottom = 6.dp), color = cf.gris, fontSize = 13.sp)
    BoutonAnnuler(etat, f.empreinte, fermer)
    BoutonFermer(fermer)
}


/** Rôle d'un membre : toucher l'autre choix émet membre.role. */
@Composable
private fun ContenuRole(etat: Etat, m: Feuille.Role, retirer: () -> Unit, fermer: () -> Unit) {
    val cf = couleursFil()
    val depuis = Instant.ofEpochMilli(m.depuis).atZone(ZoneId.systemDefault())
        .format(DateTimeFormatter.ofPattern("d MMM", Locale.FRENCH))
    Text(m.nom, color = cf.texte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    Text("Membre depuis le $depuis", Modifier.padding(bottom = 10.dp), color = cf.gris, fontSize = 13.sp)
    val choix = listOf(
        Triple("technicien", "Technicien", "Pointe, écrit, ajoute des photos"),
        Triple("responsable", "Responsable", "En plus : crée et clôt les chantiers, invite, change les rôles"),
    )
    for ((role, titre, detail) in choix) {
        HorizontalDivider(color = cf.trait)
        Row(
            Modifier.fillMaxWidth().clickable(enabled = role != m.role && !etat.occupe) { etat.changerRole(m.cle, m.nom, role, fermer) }
                .padding(horizontal = 4.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
        ) {
            val actif = role == m.role
            Box(Modifier.size(20.dp).border(2.dp, if (actif) Orange else cf.gris, CircleShape).padding(4.dp)
                .background(if (actif) Orange else Color.Transparent, CircleShape))
            Column(Modifier.weight(1f)) {
                Text(titre, color = cf.texte, fontSize = 16.sp)
                Text(detail, color = cf.gris, fontSize = 13.sp)
            }
        }
    }
    etat.message?.let { Text(it, Modifier.padding(top = 8.dp), color = MaterialTheme.colorScheme.error, fontSize = 13.sp) }
    HorizontalDivider(color = cf.trait)
    LienOrange("Retirer de l'équipe", !etat.occupe) { etat.message = null; retirer() }
    BoutonFermer(fermer)
}

/** Texte d'action orange centré, comme « Annuler l'invitation ». */
@Composable
private fun LienOrange(texte: String, actif: Boolean, action: () -> Unit) {
    Text(texte, Modifier.fillMaxWidth().clickable(enabled = actif, onClick = action).padding(vertical = 14.dp),
        color = Orange, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
}

/** Feuille du nœud, pour un responsable : son ancienneté, son empreinte, et le retrait. */
@Composable
private fun ContenuNoeud(n: Feuille.Noeud, retirer: () -> Unit, fermer: () -> Unit) {
    val cf = couleursFil()
    val empreinte = n.cle.take(12).chunked(4).joinToString(" · ")
    Text("Nœud de l'entreprise", color = cf.texte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    Text("Relié depuis le ${dateCourte(n.depuis)} · empreinte $empreinte", Modifier.padding(bottom = 6.dp), color = cf.gris, fontSize = 13.sp)
    HorizontalDivider(color = cf.trait)
    LienOrange("Retirer le nœud", true, retirer)
    BoutonFermer(fermer)
}

/** Confirmation du retrait d'un membre ou du nœud (ADR 0013). */
@Composable
private fun ContenuRetrait(etat: Etat, r: Feuille.Retrait, fermer: () -> Unit) {
    val cf = couleursFil()
    Text(if (r.noeud) "Retirer le nœud ?" else "Retirer ${r.nom} ?", color = cf.texte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    Text(
        if (r.noeud) "Il ne recevra plus rien. Pour en remettre un, rattache un nœud neuf."
        else "Il ne pourra plus rien lire ni envoyer. Ses heures passées restent. C'est définitif.",
        Modifier.padding(top = 6.dp, bottom = 8.dp), color = cf.gris, fontSize = 14.sp,
    )
    etat.message?.let { Text(it, Modifier.padding(bottom = 8.dp), color = MaterialTheme.colorScheme.error, fontSize = 13.sp) }
    Button({ etat.retirer(r.cle, r.nom, fermer) }, Modifier.padding(top = 4.dp).fillMaxWidth().height(46.dp), enabled = !etat.occupe,
        shape = RoundedCornerShape(23.dp), colors = ButtonDefaults.buttonColors(containerColor = Orange, contentColor = Color.White)) {
        Text("Retirer", fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
    Box(Modifier.height(10.dp))
    BoutonFermer(fermer)
}

/** « 13 déc. » */
private fun dateCourte(ms: Long): String = Instant.ofEpochMilli(ms).atZone(ZoneId.systemDefault())
    .format(DateTimeFormatter.ofPattern("d MMM", Locale.FRENCH))
