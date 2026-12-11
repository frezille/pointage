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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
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
import java.time.Instant
import java.time.LocalDate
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
            itemsIndexed(evs, key = { _, e -> e.optString("hash") }) { i, e ->
                val prec = evs.getOrNull(i - 1)
                val jour = jourDe(e)
                val nouveauJour = prec == null || jourDe(prec) != jour
                if (nouveauJour) SeparateurJour(jour)
                // Le nom ne s'affiche que quand l'auteur change (ou après un séparateur ou une ligne système).
                val avecNom = nouveauJour || prec?.optString("auteur") != e.optString("auteur") || estSysteme(prec)
                Bulle(etat, e, avecNom, journees) { choix = it }
            }
        }
    }
    choix?.let { j -> ActionsJournee(etat, j) { choix = null } }
}

private fun jourDe(e: JSONObject): LocalDate = Instant.ofEpochMilli(e.optLong("ts")).atZone(zone).toLocalDate()

private fun estSysteme(e: JSONObject?) =
    e?.optString("type") in setOf("canal.creation", "canal.cloture", "canal.reouverture", "correction")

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

/** Un élément du fil : nom hors de la bulle (autres membres, au changement d'auteur), heure au toucher. */
@Composable
private fun Bulle(etat: Etat, e: JSONObject, avecNom: Boolean, journees: Map<String, Journee>, choisir: (Journee) -> Unit) {
    val hash = e.optString("hash")
    val auteur = e.optString("auteur")
    val moi = auteur == etat.moi
    val ts = e.optLong("ts")
    val c = e.optJSONObject("corps") ?: JSONObject()
    // Plusieurs bulles peuvent être dépliées : l'état est propre à chaque bulle (clé du fil = hash).
    var deplie by remember(hash) { mutableStateOf(false) }
    val envoye = hash in etat.envoyes
    val qui = if (avecNom && !moi) etat.nom(auteur) else null
    val bascule = { deplie = !deplie }
    when (e.optString("type")) {
        "canal.creation", "canal.cloture", "canal.reouverture", "correction" ->
            Systeme(apercu(etat, e), ts, deplie, bascule)
        "pointage.journee" -> {
            val j = journees[hash]
            if (j == null) Systeme("${etat.nom(auteur)} : pointage annulé", ts, deplie, bascule)
            else Rangee(moi, qui, quand(ts) + if (moi) " · appui long pour corriger" else "", deplie) {
                CartePointage(j, moi, envoye, bascule) { if (moi) choisir(j) }
            }
        }
        "message.photo" -> Rangee(moi, qui, quand(ts), deplie) {
            BullePhoto(etat, moi, envoye, c.optString("fichier"), c.optString("legende"), bascule)
        }
        "message.texte" -> Rangee(moi, qui, quand(ts), deplie) {
            Message(moi, envoye, c.optString("texte"), inconnu = false, bascule)
        }
        else -> Rangee(moi, qui, quand(ts), deplie) {
            Message(moi, envoye, c.optString("apercu").ifBlank { e.optString("type") },
                inconnu = e.optString("type") != "pointage", bascule)
        }
    }
}

/** Nom au-dessus, contenu, puis heure en petit si dépliée, le tout aligné du côté de l'auteur. */
@Composable
private fun Rangee(moi: Boolean, qui: String?, quand: String, deplie: Boolean, contenu: @Composable () -> Unit) {
    Column(Modifier.pleine(), horizontalAlignment = if (moi) Alignment.End else Alignment.Start) {
        if (qui != null) Text(qui, Modifier.padding(start = 8.dp, bottom = 2.dp), fontWeight = FontWeight.SemiBold,
            fontSize = 12.sp, color = MaterialTheme.colorScheme.primary)
        contenu()
        if (deplie) Text(quand, Modifier.padding(horizontal = 8.dp, vertical = 2.dp), fontSize = 11.sp,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Heure ; précédée du jour quand ce n'est pas aujourd'hui. */
private fun quand(ts: Long): String {
    val jour = Instant.ofEpochMilli(ts).atZone(zone).toLocalDate()
    return if (jour == LocalDate.now(zone)) heure(ts) else "${jourCourt(ts)} · ${heure(ts)}"
}

/** Séparateur de jour discret, centré. */
@Composable
private fun SeparateurJour(jour: LocalDate) {
    val aujourdhui = LocalDate.now(zone)
    val texte = when (jour) {
        aujourdhui -> "Aujourd'hui"
        aujourdhui.minusDays(1) -> "Hier"
        else -> jourLong(jour)
    }
    Box(Modifier.pleine().padding(top = 6.dp), contentAlignment = Alignment.Center) {
        Text(texte, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Horloge : pas encore parti ; coche : confirmé par le nœud ou déposé dans la boîte. */
@Composable
private fun Statut(envoye: Boolean, modifier: Modifier = Modifier) {
    Icon(if (envoye) Pictos.coche else Pictos.horloge, if (envoye) "Envoyé" else "En attente", modifier.size(13.dp))
}

/** Photo en vignette ; au toucher, plein écran. Absente : elle arrive à la prochaine synchro. */
@Composable
private fun BullePhoto(etat: Etat, moi: Boolean, envoye: Boolean, fichier: String, legende: String, bascule: () -> Unit) {
    val contexte = androidx.compose.ui.platform.LocalContext.current
    // Relue quand la synchro a fini (etat.occupe repasse à faux) : la photo téléchargée apparaît.
    val vignette = remember(fichier, etat.occupe) { lirePhoto(contexte, fichier, 400) }
    var plein by remember { mutableStateOf(false) }
    Surface(
        Modifier.widthIn(max = 300.dp).clickable(onClick = bascule), shape = RoundedCornerShape(16.dp),
        color = if (moi) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface,
    ) {
        Column(Modifier.padding(6.dp)) {
            if (vignette != null) {
                // Toucher la photo l'ouvre ; le reste de la bulle montre l'heure.
                androidx.compose.foundation.Image(
                    vignette.asImageBitmap(), "Photo", Modifier.clickable { plein = true },
                )
            } else Text("Photo en attente", Modifier.padding(12.dp))
            if (legende.isNotBlank()) Text(legende, Modifier.padding(4.dp))
            if (moi) Statut(envoye, Modifier.align(Alignment.End).padding(horizontal = 4.dp))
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
private fun Systeme(texte: String, ts: Long, deplie: Boolean, bascule: () -> Unit) {
    Column(Modifier.pleine(), horizontalAlignment = Alignment.CenterHorizontally) {
        Surface(Modifier.clickable(onClick = bascule), shape = RoundedCornerShape(12.dp),
            color = MaterialTheme.colorScheme.surfaceVariant) {
            Text(texte, Modifier.padding(horizontal = 12.dp, vertical = 5.dp), fontSize = 13.sp)
        }
        if (deplie) Text(quand(ts), Modifier.padding(2.dp), fontSize = 11.sp,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun Message(moi: Boolean, envoye: Boolean, texte: String, inconnu: Boolean, bascule: () -> Unit) {
    Surface(
        Modifier.widthIn(max = 300.dp).clickable(onClick = bascule), shape = RoundedCornerShape(16.dp),
        color = if (moi) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface,
        border = if (inconnu) BorderStroke(1.dp, Color.Gray) else null,
    ) {
        Column(Modifier.padding(10.dp)) {
            Text(texte)
            if (inconnu) Text("Contenu pas encore pris en charge. Mettre à jour l'appli.", fontSize = 12.sp)
            if (moi) Statut(envoye, Modifier.align(Alignment.End))
        }
    }
}

/** Carte de pointage : la journée et son temps sur site, calculé. Appui : heure ; appui long : actions. */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun CartePointage(j: Journee, moi: Boolean, envoye: Boolean, bascule: () -> Unit, actions: () -> Unit) {
    val d = LocalDate.parse(j.jour)
    Surface(
        Modifier.widthIn(max = 320.dp).combinedClickable(onClick = bascule, onLongClick = actions),
        shape = RoundedCornerShape(16.dp), color = FondOrange, contentColor = Color(0xFF141821),
        border = BorderStroke(2.dp, Orange),
    ) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("Pointage · ${jourLong(d)}", color = Orange, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
            Text("${hm(j.surSiteMin)}  sur site", fontSize = 26.sp, fontWeight = FontWeight.Bold)
            Ligne("Départ ${LIEUX[j.lieuDepart]?.lowercase()}", heure(j.depart))
            Ligne("Retour ${LIEUX[j.lieuRetour]?.lowercase()}", heure(j.retour))
            Ligne("Trajets aller / retour", "${j.trajetAllerMin} / ${j.trajetRetourMin} min")
            Ligne("Pause", "${j.pauseMin} min")
            if (j.corrige) Text("Corrigé : ${j.motifs.joinToString(", ")}", fontSize = 13.sp)
            if (moi) Statut(envoye, Modifier.align(Alignment.End))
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
