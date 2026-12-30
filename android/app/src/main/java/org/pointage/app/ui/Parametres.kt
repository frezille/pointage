package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.TextButton
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import org.pointage.app.Arriere
import org.pointage.app.REFUS_DEJA_UN_NOEUD
import uniffi.pointage_ffi.DefiConsole
import uniffi.pointage_ffi.Provenance
import uniffi.pointage_ffi.Rattachement
import uniffi.pointage_ffi.lireDefiConsole
import uniffi.pointage_ffi.lireRattachement
import org.pointage.app.Etat
import org.pointage.app.Vue

/** Réglages de cet appareil : profil, synchronisation, notifications. `retour` est l'onglet d'origine. */
@Composable
fun Parametres(etat: Etat, retour: Vue) {
    val cf = couleursFil()
    val contexte = LocalContext.current
    val version = remember {
        runCatching { contexte.packageManager.getPackageInfo(contexte.packageName, 0).versionName }.getOrNull() ?: ""
    }
    var code by remember { mutableStateOf<String?>(null) }
    // Hors du fil principal : le calcul des enveloppes à déposer peut être long après une adhésion.
    val attente by produceState(0 to 0, etat.evenements, etat.derniereSynchro) {
        value = withContext(Dispatchers.IO) { etat.enAttente() }
    }
    val responsable = etat.role == "responsable"
    var defi by remember { mutableStateOf<DefiConsole?>(null) }
    var rattachement by remember { mutableStateOf<Rattachement?>(null) }
    var resultat by remember { mutableStateOf<String?>(null) }
    val scan = rememberLauncherForActivityResult(ScanContract()) { r ->
        r.contents?.let { t ->
            defi = lireDefiConsole(t)
            rattachement = lireRattachement(t)
            if (defi == null && rattachement == null) etat.message = "Ce code n'est pas celui d'un nœud Pointage."
            if (rattachement != null && etat.aUnNoeud) {
                rattachement = null
                etat.message = REFUS_DEJA_UN_NOEUD
            }
        }
    }
    Scaffold(
        topBar = { BarreHaute("Paramètres", null, { etat.vue = retour }, etat, synchro = false) },
        containerColor = cf.fond,
    ) { p ->
        Column(Modifier.padding(p).imePadding().verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            SectionTitre("Mon profil")
            Rangee("Prénom", etat.noms[etat.moi] ?: "")
            Rangee("Rôle", etat.role.orEmpty().replaceFirstChar { it.uppercase() })
            Rangee("Appareil", "clé ${etat.moi.take(4)}…${etat.moi.takeLast(4)}")

            SectionTitre("Synchronisation")
            Rangee("Dernière synchro", ilYa(etat.derniereSynchro),
                point = if (etat.derniereSynchro > 0) cf.pointVert else cf.gris)
            Rangee("En attente d'envoi", attente.first.toString())
            if (attente.second > 0) Rangee("Reçus en attente", attente.second.toString())
            if (responsable) {
                AdresseChamp("Boîte aux lettres", etat.boite, null) { etat.reglerBoite(it) }
                AdresseChamp("Nœud d'entreprise", etat.noeud, "Facultatif. Le nœud archive tout chez vous.") { etat.reglerNoeud(it) }
                BoutonDiscret("Inviter le nœud", Modifier.padding(horizontal = 16.dp), !etat.occupe) {
                    etat.inviterNoeud { code = it }
                }
                code?.let {
                    Text("POINTAGE_INVITATION=$it", Modifier.padding(start = 20.dp, end = 16.dp, top = 8.dp),
                        color = cf.gris, fontSize = 13.sp)
                }
            } else {
                etat.boite?.let { Rangee("Boîte aux lettres", it) }
                etat.noeud?.let { Rangee("Nœud d'entreprise", it) }
            }
            if (responsable) {
                SectionTitre("Nœud sur un ordinateur")
                BoutonDiscret("Scanner le code du nœud", Modifier.padding(horizontal = 16.dp), !etat.occupe) {
                    resultat = null
                    scan.launch(ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setBeepEnabled(false)
                        .setOrientationLocked(false).setPrompt("Scanne le code affiché par la page du nœud"))
                }
                resultat?.let { Text(it, Modifier.padding(16.dp, 8.dp), color = cf.gris, fontSize = 14.sp) }
            }
            etat.message?.let { Text(it, Modifier.padding(16.dp, 8.dp), color = MaterialTheme.colorScheme.error, fontSize = 14.sp) }

            if (etat.boite != null) {
                SectionTitre("Notifications")
                Interrupteur("En arrière-plan", etat.arrierePlan) { etat.reglerArrierePlan(it) }
                Rangee("Mode", when (etat.notifications) {
                    Arriere.Mode.DIRECT -> "Directes"
                    Arriere.Mode.UNIFIEDPUSH -> "UnifiedPush"
                    Arriere.Mode.PERIODIQUE -> "Périodiques"
                    else -> "Coupées"
                })
            }

            SectionTitre("À propos")
            Rangee("Version", version)
            Rangee("Entreprise", etat.entreprise.orEmpty())
        }
    }
    defi?.let { d -> ConfirmerConsole(etat, d, { defi = null }) { resultat = "Console ouverte sur l'ordinateur." } }
    rattachement?.let { o -> ConfirmerRattachement(etat, o, { rattachement = null }) { resultat = "Nœud rattaché." } }
}

/** Confirmation avant d'ouvrir la console : elle montre les données de toute l'équipe. */
@Composable
private fun ConfirmerConsole(etat: Etat, defi: DefiConsole, fermer: () -> Unit, ouverte: () -> Unit) {
    var p by remember(defi) { mutableStateOf<Provenance?>(null) }
    LaunchedEffect(defi) { etat.lireProvenance(defi, { p = it }, fermer) }
    val cf = couleursFil()
    AlertDialog(
        onDismissRequest = fermer,
        title = { Text("Ouvrir la console ?") },
        text = {
            Column {
                Column(
                    Modifier.fillMaxWidth().padding(bottom = 10.dp)
                        .background(cf.champ, RoundedCornerShape(12.dp)).padding(horizontal = 12.dp, vertical = 10.dp),
                ) {
                    Text(p?.appareil ?: "…", fontWeight = FontWeight.SemiBold)
                    p?.let { Text(listOfNotNull("Demandé ${ilYA(it.ageMs)}", it.ip).joinToString(" · "), color = cf.gris, fontSize = 13.sp) }
                }
                Text("L'ordinateur verra les heures et les fils de toute l'équipe pendant 12 h. Ouvre seulement si c'est l'ordinateur devant toi.")
            }
        },
        confirmButton = { TextButton({ fermer(); etat.ouvrirConsole(defi, ouverte) }, enabled = p != null) { Text("Ouvrir") } },
        dismissButton = { TextButton(fermer) { Text("Annuler") } },
    )
}

/** Confirmation avant de rattacher un nœud : il recevra tout le journal de l'entreprise. */
@Composable
private fun ConfirmerRattachement(etat: Etat, qr: Rattachement, fermer: () -> Unit, fait: () -> Unit) {
    AlertDialog(
        onDismissRequest = fermer,
        title = { Text("Rattacher ce nœud ?") },
        text = { Text("${qr.origine}\n\nCe nœud recevra tout le journal de l'entreprise. Vérifie que c'est bien l'adresse de ton nœud.") },
        confirmButton = { TextButton({ fermer(); etat.rattacherNoeud(qr, fait) }) { Text("Rattacher") } },
        dismissButton = { TextButton(fermer) { Text("Annuler") } },
    )
}

/** Libellé gris d'une section. */
@Composable
fun SectionTitre(titre: String) {
    Text(titre, Modifier.padding(start = 16.dp, end = 16.dp, top = 18.dp, bottom = 6.dp), color = couleursFil().gris, fontSize = 13.sp)
}

/** Une rangée : libellé à gauche, valeur grise à droite, filet dessous. */
@Composable
private fun Rangee(libelle: String, valeur: String, point: Color? = null) {
    val cf = couleursFil()
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        point?.let { Box(Modifier.padding(end = 6.dp).size(8.dp).background(it, CircleShape)) }
        Text(libelle, color = cf.texte, fontSize = 15.sp)
        Text(valeur, Modifier.weight(1f).padding(start = 12.dp), color = cf.gris, fontSize = 15.sp,
            maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = androidx.compose.ui.text.style.TextAlign.End)
    }
    HorizontalDivider(color = cf.trait)
}

/** Rangée à interrupteur : 44 × 26 dp, orange allumé, gris éteint. */
@Composable
private fun Interrupteur(libelle: String, actif: Boolean, change: (Boolean) -> Unit) {
    val cf = couleursFil()
    Row(
        Modifier.fillMaxWidth().toggleable(actif, role = Role.Switch, onValueChange = change)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(libelle, color = cf.texte, fontSize = 15.sp)
        Box(
            Modifier.size(44.dp, 26.dp).clip(RoundedCornerShape(13.dp)).background(if (actif) Orange else cf.interrupteurOff).padding(3.dp),
            contentAlignment = if (actif) Alignment.CenterEnd else Alignment.CenterStart,
        ) { Box(Modifier.size(20.dp).background(Color.White, CircleShape)) }
    }
    HorizontalDivider(color = cf.trait)
}

/** Adresse enregistrée à la validation du clavier, ou par « Enregistrer » dès que la valeur change. */
@Composable
private fun AdresseChamp(libelle: String, enregistree: String?, aide: String?, valider: (String) -> Unit) {
    var texte by remember(enregistree) { mutableStateOf(enregistree.orEmpty()) }
    val modifie = texte.trim().trimEnd('/') != enregistree.orEmpty()
    Column(Modifier.padding(horizontal = 16.dp).padding(top = 12.dp)) {
        Champ(texte, { texte = it }, Modifier.fillMaxWidth(), libelle = libelle, indice = "https://exemple.fr", aide = aide,
            actionClavier = { if (modifie) valider(texte) })
        if (modifie) BoutonDiscret("Enregistrer", Modifier.padding(top = 10.dp), true) { valider(texte) }
    }
}

/** Bouton secondaire sans accent : fond du champ, texte courant. */
@Composable
fun BoutonDiscret(texte: String, modifier: Modifier = Modifier, actif: Boolean = true, clic: () -> Unit) {
    val cf = couleursFil()
    Button(clic, modifier.fillMaxWidth().height(44.dp).padding(top = 0.dp), enabled = actif, shape = RoundedCornerShape(22.dp),
        colors = ButtonDefaults.buttonColors(containerColor = cf.champ, contentColor = cf.texte,
            disabledContainerColor = cf.champ, disabledContentColor = cf.gris)) {
        Text(texte, fontSize = 15.sp)
    }
}

/** « il y a 8 s », « il y a 2 min » : le défi vit 60 s, l'âge reste court. */
private fun ilYA(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return if (s < 60) "il y a $s s" else "il y a ${s / 60} min"
}
