@file:OptIn(ExperimentalMaterial3Api::class)

package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.sp
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.json.JSONObject
import org.pointage.app.Chantier
import org.pointage.app.Etat
import org.pointage.app.Vue

@Composable
fun BarreHaute(titre: String, sousTitre: String?, retour: (() -> Unit)?, etat: Etat, plus: @Composable () -> Unit = {}) {
    TopAppBar(
        title = {
            Column {
                Text(titre, maxLines = 1, overflow = TextOverflow.Ellipsis)
                sousTitre?.let { Text(it, style = MaterialTheme.typography.bodySmall, maxLines = 1, color = SousTitreBarre) }
            }
        },
        navigationIcon = { retour?.let { IconButton(it) { Icon(Pictos.retour, "Retour") } } },
        actions = {
            plus()
            IconButton({ etat.synchroniser() }, enabled = !etat.occupe) { Icon(Pictos.synchro, "Synchroniser") }
        },
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = Cobalt, titleContentColor = Color.White,
            navigationIconContentColor = Color.White, actionIconContentColor = Color.White,
        ),
    )
}

@Composable
fun Chantiers(etat: Etat) {
    var nouveau by remember { mutableStateOf(false) }
    val liste = etat.chantiers()
    Scaffold(
        topBar = { BarreHaute("Chantiers", etat.entreprise, null, etat) },
        bottomBar = { BarreBasse(etat) },
        containerColor = couleursFil().fond,
        floatingActionButton = {
            if (etat.role == "responsable") {
                FloatingActionButton({ nouveau = true }, containerColor = Orange, contentColor = Color.White,
                    shape = RoundedCornerShape(16.dp), modifier = Modifier.size(52.dp)) {
                    Icon(Pictos.plus, "Nouveau chantier")
                }
            }
        },
    ) { p ->
        LazyColumn(Modifier.padding(p)) {
            etat.message?.let { item { Text(it, Modifier.padding(16.dp), color = MaterialTheme.colorScheme.error) } }
            if (liste.isEmpty()) item {
                Text(
                    if (etat.role == "responsable") "Aucun chantier : crée le premier avec +." else "Aucun chantier pour l'instant.",
                    Modifier.padding(16.dp),
                )
            }
            items(liste, key = { it.id }) { LigneChantier(etat, it) }
        }
    }
    if (nouveau) NouveauChantier(etat) { nouveau = false }
}

@Composable
private fun LigneChantier(etat: Etat, c: Chantier) {
    val cf = couleursFil()
    val dernier = etat.fil(c.id).lastOrNull()
    val nonLus = etat.nonLus(c.id)
    val lu = nonLus == 0
    Row(
        Modifier.fillMaxWidth().alpha(if (c.clos) 0.55f else 1f)
            .clickable { etat.vue = Vue.Fil(c.id) }.padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(44.dp).background(cf.avatar, CircleShape), contentAlignment = Alignment.Center) {
            Text(c.client.take(1).uppercase(), color = cf.initiale, fontWeight = FontWeight.SemiBold)
        }
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Bottom) {
                Text(c.client, Modifier.weight(1f), color = cf.texte, fontSize = 16.sp,
                    fontWeight = if (lu) FontWeight.Normal else FontWeight.Bold,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(heureListe(dernier?.optLong("ts") ?: c.dernier), color = if (lu) cf.gris else Orange, fontSize = 12.sp)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (c.clos) "Chantier clôturé" else dernier?.let { apercuListe(etat, it) } ?: c.detail,
                    Modifier.weight(1f), color = if (lu) cf.gris else cf.texte, fontSize = 14.sp,
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                if (!lu) Text(
                    nonLus.toString(),
                    Modifier.defaultMinSize(minWidth = 20.dp).height(20.dp)
                        .background(Orange, RoundedCornerShape(10.dp)).padding(horizontal = 6.dp),
                    color = Color.White, fontSize = 12.sp, fontWeight = FontWeight.Bold,
                    lineHeight = 20.sp, textAlign = TextAlign.Center,
                )
            }
        }
    }
    HorizontalDivider(color = cf.trait)
}

/** Aperçu de la liste : « Marc : … », « Vous : … », pointage en « Pointage 7 h 30 – 12 h 00 ». */
private fun apercuListe(etat: Etat, e: JSONObject): String {
    val type = e.optString("type")
    if (type.startsWith("canal.") || type == "correction") return apercu(etat, e, vous = true)
    val auteur = e.optString("auteur")
    val qui = if (auteur == etat.moi) "Vous" else etat.nom(auteur)
    val c = e.optJSONObject("corps") ?: JSONObject()
    val texte = if (type == "pointage.journee") {
        val dep = c.optJSONObject("depart")?.optLong("heure") ?: 0L
        val ret = c.optJSONObject("retour")?.optLong("heure") ?: 0L
        "Pointage ${heureEspacee(dep)} – ${heureEspacee(ret)}"
    } else c.optString("apercu").ifBlank { "contenu à mettre à jour" }
    return "$qui : $texte"
}

/** Une ligne de résumé d'un événement, pour la liste des chantiers. */
fun apercu(etat: Etat, e: JSONObject, vous: Boolean = false): String {
    val auteur = e.optString("auteur")
    val qui = if (vous && auteur == etat.moi) "vous" else etat.nom(auteur)
    val c = e.optJSONObject("corps") ?: JSONObject()
    return when (e.optString("type")) {
        "canal.creation" -> "Chantier créé par $qui"
        "canal.cloture" -> "Clôturé par $qui"
        "canal.reouverture" -> "Rouvert par $qui"
        "pointage.journee" -> "$qui : pointage du ${c.optString("jour")}"
        "correction" -> "$qui : correction (${c.optString("motif")})"
        "pointage" -> "$qui : pointage"
        else -> "$qui : ${c.optString("apercu").ifBlank { "contenu à mettre à jour" }}"
    }
}

@Composable
private fun NouveauChantier(etat: Etat, fermer: () -> Unit) {
    var client by remember { mutableStateOf("") }
    var equipement by remember { mutableStateOf("") }
    var motif by remember { mutableStateOf("dépannage") }
    AlertDialog(
        onDismissRequest = fermer,
        title = { Text("Nouveau chantier") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(client, { client = it }, label = { Text("Client") })
                OutlinedTextField(equipement, { equipement = it }, label = { Text("Équipement") })
                OutlinedTextField(motif, { motif = it }, label = { Text("Motif") })
            }
        },
        confirmButton = {
            TextButton({
                val corps = JSONObject().put("client", client.trim()).put("equipement", equipement.trim())
                    .put("motif", motif.trim())
                etat.emettre("canal.creation", corps) { fermer() }
            }, enabled = client.isNotBlank() && !etat.occupe) { Text("Créer") }
        },
        dismissButton = { TextButton(fermer) { Text("Annuler") } },
    )
}
