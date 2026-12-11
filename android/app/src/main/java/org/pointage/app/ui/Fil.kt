package org.pointage.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxWidth as pleine
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import org.pointage.app.Etat
import org.pointage.app.Vue
import org.pointage.app.lirePhoto
import androidx.compose.ui.graphics.asImageBitmap
import uniffi.pointage_ffi.Journee

/** Le fil d'un chantier : une discussion où chaque événement est une bulle. */
@Composable
fun Fil(etat: Etat, canal: String) {
    val chantier = etat.chantiers().firstOrNull { it.id == canal }
    val evs = etat.fil(canal)
    // Journées dans leur état courant (corrections appliquées), par hash d'origine.
    val journees = remember(evs.size) { etat.appareil.journeesDuCanal(canal).associateBy { it.hash } }
    var choix by remember { mutableStateOf<Journee?>(null) }
    val liste = rememberLazyListState()
    LaunchedEffect(evs.size) { if (evs.isNotEmpty()) liste.scrollToItem(evs.size - 1) }
    Scaffold(
        topBar = { BarreHaute(chantier?.client ?: "Chantier", chantier?.detail, { etat.vue = Vue.Chantiers }, etat) {
            if (etat.role == "responsable" && chantier != null) {
                TextButton({ etat.cloturer(canal, !chantier.clos) }, enabled = !etat.occupe,
                    colors = ButtonDefaults.textButtonColors(contentColor = Color.White)) {
                    Text(if (chantier.clos) "Rouvrir" else "Clôturer")
                }
            }
        } },
        bottomBar = { if (chantier?.clos == false) BarreSaisie(etat, canal) else Text("Chantier clôturé.", Modifier.padding(16.dp)) },
    ) { p ->
        LazyColumn(
            Modifier.padding(p).fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainerLow),
            state = liste,
            verticalArrangement = Arrangement.spacedBy(8.dp),
            contentPadding = androidx.compose.foundation.layout.PaddingValues(10.dp),
        ) {
            etat.message?.let { item { Text(it, color = MaterialTheme.colorScheme.error) } }
            items(evs, key = { it.optString("hash") }) { e -> Bulle(etat, e, journees) { choix = it } }
        }
    }
    choix?.let { j -> ActionsJournee(etat, j) { choix = null } }
}

/** Barre du bas : message, et le gros bouton Pointer tant que le champ est vide. */
@Composable
private fun BarreSaisie(etat: Etat, canal: String) {
    var texte by remember { mutableStateOf("") }
    val choisirPhoto = androidx.activity.compose.rememberLauncherForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia(),
    ) { uri -> if (uri != null) etat.envoyerPhoto(canal, uri) }
    Row(
        Modifier.fillMaxWidth().navigationBarsPadding().padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        IconButton({
            choisirPhoto.launch(androidx.activity.result.PickVisualMediaRequest(
                androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia.ImageOnly))
        }, enabled = !etat.occupe) { Icon(Pictos.photo, "Photo") }
        OutlinedTextField(texte, { texte = it.take(2000) }, Modifier.weight(1f), placeholder = { Text("Message") },
            shape = RoundedCornerShape(24.dp), maxLines = 4)
        if (texte.isNotBlank()) {
            Button(
                { etat.envoyerMessage(canal, texte.trim()) { texte = "" } },
                Modifier.height(52.dp), enabled = !etat.occupe,
                colors = ButtonDefaults.buttonColors(containerColor = Cobalt, contentColor = Color.White),
            ) { Icon(Pictos.envoyer, "Envoyer") }
        } else {
            Button(
                { etat.vue = Vue.Saisie(canal) },
                Modifier.height(52.dp),
                colors = ButtonDefaults.buttonColors(containerColor = Orange, contentColor = Color.White),
            ) {
                Icon(Pictos.horloge, null)
                Text(" Pointer", fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

@Composable
private fun Bulle(etat: Etat, e: JSONObject, journees: Map<String, Journee>, choisir: (Journee) -> Unit) {
    val auteur = e.optString("auteur")
    val moi = auteur == etat.moi
    val c = e.optJSONObject("corps") ?: JSONObject()
    when (e.optString("type")) {
        "canal.creation", "canal.cloture", "canal.reouverture", "correction" -> Systeme(apercu(etat, e))
        "pointage.journee" -> {
            val j = journees[e.optString("hash")]
            if (j == null) Systeme("${etat.nom(auteur)} : pointage annulé")
            else CartePointage(etat, j, e.optLong("ts"), moi) { if (moi) choisir(j) }
        }
        "message.photo" -> BullePhoto(etat, etat.nom(auteur), moi, heure(e.optLong("ts")), c.optString("fichier"), c.optString("legende"))
        "message.texte" -> Message(etat.nom(auteur), moi, heure(e.optLong("ts")), c.optString("texte"), inconnu = false)
        else -> Message(
            etat.nom(auteur), moi, heure(e.optLong("ts")),
            c.optString("apercu").ifBlank { e.optString("type") },
            inconnu = e.optString("type") != "pointage",
        )
    }
}

/** Photo en vignette ; au toucher, plein écran. Absente : elle arrive à la prochaine synchro. */
@Composable
private fun BullePhoto(etat: Etat, qui: String, moi: Boolean, quand: String, fichier: String, legende: String) {
    val contexte = androidx.compose.ui.platform.LocalContext.current
    // Relue quand la synchro a fini (etat.occupe repasse à faux) : la photo téléchargée apparaît.
    val vignette = remember(fichier, etat.occupe) { lirePhoto(contexte, fichier, 400) }
    var plein by remember { mutableStateOf(false) }
    Box(Modifier.pleine(), contentAlignment = if (moi) Alignment.CenterEnd else Alignment.CenterStart) {
        Surface(
            Modifier.widthIn(max = 300.dp), shape = RoundedCornerShape(16.dp),
            color = if (moi) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface,
        ) {
            Column(Modifier.padding(6.dp)) {
                if (!moi) Text(qui, Modifier.padding(4.dp), fontWeight = FontWeight.SemiBold,
                    fontSize = 13.sp, color = MaterialTheme.colorScheme.primary)
                if (vignette != null) {
                    androidx.compose.foundation.Image(
                        vignette.asImageBitmap(), "Photo", Modifier.clickable { plein = true },
                    )
                } else Text("Photo en attente", Modifier.padding(12.dp))
                if (legende.isNotBlank()) Text(legende, Modifier.padding(4.dp))
                Text(quand, Modifier.align(Alignment.End).padding(horizontal = 4.dp), fontSize = 11.sp)
            }
        }
    }
    if (plein) {
        val grande = remember(fichier) { lirePhoto(contexte, fichier, 1600) }
        androidx.compose.ui.window.Dialog({ plein = false }) {
            if (grande != null) androidx.compose.foundation.Image(
                grande.asImageBitmap(), "Photo", Modifier.fillMaxWidth().clickable { plein = false },
            )
        }
    }
}

@Composable
private fun Systeme(texte: String) {
    Box(Modifier.pleine(), contentAlignment = Alignment.Center) {
        Surface(shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.surfaceVariant) {
            Text(texte, Modifier.padding(horizontal = 12.dp, vertical = 5.dp), fontSize = 13.sp)
        }
    }
}

@Composable
private fun Message(qui: String, moi: Boolean, quand: String, texte: String, inconnu: Boolean) {
    Box(Modifier.pleine(), contentAlignment = if (moi) Alignment.CenterEnd else Alignment.CenterStart) {
        Surface(
            Modifier.widthIn(max = 300.dp), shape = RoundedCornerShape(16.dp),
            color = if (moi) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface,
            border = if (inconnu) BorderStroke(1.dp, Color.Gray) else null,
        ) {
            Column(Modifier.padding(10.dp)) {
                if (!moi) Text(qui, fontWeight = FontWeight.SemiBold, fontSize = 13.sp, color = MaterialTheme.colorScheme.primary)
                Text(texte)
                if (inconnu) Text("Contenu pas encore pris en charge. Mettre à jour l'appli.", fontSize = 12.sp)
                Text(quand, Modifier.align(Alignment.End), fontSize = 11.sp)
            }
        }
    }
}

/** Carte de pointage : la journée et son temps sur site, calculé. */
@Composable
private fun CartePointage(etat: Etat, j: Journee, ts: Long, moi: Boolean, toucher: () -> Unit) {
    val d = java.time.LocalDate.parse(j.jour)
    Box(Modifier.pleine(), contentAlignment = if (moi) Alignment.CenterEnd else Alignment.CenterStart) {
        Surface(
            Modifier.widthIn(max = 320.dp).clickable(enabled = moi, onClick = toucher),
            shape = RoundedCornerShape(16.dp), color = FondOrange, contentColor = Color(0xFF141821),
            border = BorderStroke(2.dp, Orange),
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                if (!moi) Text(etat.nom(j.auteur), color = Orange, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                Text("Pointage · ${jourLong(d)}", color = Orange, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                Text("${hm(j.surSiteMin)}  sur site", fontSize = 26.sp, fontWeight = FontWeight.Bold)
                Ligne("Départ ${LIEUX[j.lieuDepart]?.lowercase()}", heure(j.depart))
                Ligne("Retour ${LIEUX[j.lieuRetour]?.lowercase()}", heure(j.retour))
                Ligne("Trajets aller / retour", "${j.trajetAllerMin} / ${j.trajetRetourMin} min")
                Ligne("Pause", "${j.pauseMin} min")
                if (j.corrige) Text("Corrigé : ${j.motifs.joinToString(", ")}", fontSize = 13.sp)
                Text("${heure(ts)} · signé${if (moi) " · toucher pour corriger" else ""}", fontSize = 11.sp,
                    modifier = Modifier.align(Alignment.End))
            }
        }
    }
}

@Composable
private fun Ligne(a: String, b: String) {
    Row(Modifier.widthIn(min = 240.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        Text(a, fontSize = 14.sp); Text(b, fontSize = 14.sp)
    }
}

/** Corriger (nouvelle saisie qui remplace) ou annuler une journée, avec motif. */
@Composable
private fun ActionsJournee(etat: Etat, j: Journee, fermer: () -> Unit) {
    var motif by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = fermer,
        title = { Text("Pointage du ${j.jour}") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Corriger ouvre la saisie. Pour annuler, donne un motif.")
                OutlinedTextField(motif, { motif = it }, label = { Text("Motif de l'annulation") })
            }
        },
        confirmButton = {
            TextButton({ fermer(); etat.vue = Vue.Saisie(j.canal, j) }) { Text("Corriger") }
        },
        dismissButton = {
            TextButton({
                val corps = JSONObject().put("ref", j.hash).put("annule", true).put("motif", motif.trim())
                etat.emettre("correction", corps) { fermer() }
            }, enabled = motif.isNotBlank()) { Text("Annuler la journée") }
        },
    )
}
