@file:OptIn(ExperimentalMaterial3Api::class)

package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.pointage.app.Etat
import uniffi.pointage_ffi.Journee
import java.time.LocalDate

private val tnum = TextStyle(fontFeatureSettings = "tnum")

/** Feuille « Exporter mes heures » : période, format, puis partage Android. Rien ne part sans ce geste. */
@Composable
fun ExporterHeures(etat: Etat, lundi: LocalDate, toutes: List<Journee>, fermer: () -> Unit) {
    val cf = couleursFil()
    val contexte = LocalContext.current
    val liste = remember(lundi) { periodes(lundi, LocalDate.now()) }
    var choix by remember { mutableStateOf(0) }
    var pdf by remember { mutableStateOf(true) }
    val periode = liste[choix]
    val js = toutes.filter { periode.contient(it) }.sortedBy { it.depart }
    val prenom = etat.noms[etat.moi].orEmpty()
    val chantiers = etat.chantiers().associate { it.id to it }
    // Un brouillon (ADR 0018) n'a pas encore de chantier.
    val libelle = { id: String ->
        if (id.isEmpty()) "À rattacher" else chantiers[id]?.let { c -> listOf(c.client, c.detail).filter { it.isNotBlank() }.joinToString(" · ") } ?: "Chantier"
    }
    ModalBottomSheet(
        onDismissRequest = fermer, containerColor = cf.feuille, scrimColor = cf.voile,
        shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp),
        dragHandle = { Box(Modifier.padding(top = 10.dp, bottom = 12.dp).size(36.dp, 4.dp).background(cf.interrupteurOff, RoundedCornerShape(2.dp))) },
    ) {
        Column(Modifier.navigationBarsPadding().padding(bottom = 16.dp)) {
            Text("Exporter mes heures", Modifier.padding(horizontal = 16.dp), color = cf.texte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Text("$prenom · faits seulement, sans calcul de paie", Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp), color = cf.gris, fontSize = 13.sp)
            Etiquette(cf, "Période")
            // Une période par ligne, comme les formats : pas de retour à la ligne au milieu des choix.
            liste.forEachIndexed { i, p -> Radio(cf, p.libelle, p.texte, i == choix) { choix = i } }
            Resume(cf, js)
            Etiquette(cf, "Format")
            Radio(cf, "PDF", "Feuille d'heures à lire ou imprimer", pdf) { pdf = true }
            Radio(cf, "CSV", "Pour un tableur, même format que la console", !pdf) { pdf = false }
            Row(Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(fermer, Modifier.weight(1f).height(44.dp), shape = RoundedCornerShape(22.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = cf.champ, contentColor = cf.texte)) { Text("Fermer", fontSize = 15.sp, fontWeight = FontWeight.SemiBold) }
                // Le fichier est établi sur l'appareil, puis ouvert dans l'appli installée ou partagé : toujours un geste.
                val produire = {
                    val f = fichierExport(contexte, prenom, periode, if (pdf) "pdf" else "csv")
                    if (pdf) pdf(prenom, etat.entreprise.orEmpty(), periode, js, totauxDe(etat, periode), libelle, LocalDate.now(), f)
                    else ecrireCsv(f, csv(js, prenom, libelle))
                    f to (if (pdf) "application/pdf" else "text/csv")
                }
                Button({
                    val (f, type) = produire()
                    if (!ouvrir(contexte, f, type)) android.widget.Toast.makeText(contexte, "Aucune appli pour ouvrir ce fichier : utilise Partager.", android.widget.Toast.LENGTH_LONG).show()
                }, Modifier.weight(1f).height(44.dp), shape = RoundedCornerShape(22.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = cf.champ, contentColor = cf.texte)) { Text("Ouvrir", fontSize = 15.sp, fontWeight = FontWeight.SemiBold) }
                Button({
                    val (f, type) = produire()
                    partager(contexte, f, type)
                }, Modifier.weight(1f).height(44.dp), shape = RoundedCornerShape(22.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = Orange, contentColor = Color.White)) { Text("Partager", fontSize = 15.sp, fontWeight = FontWeight.SemiBold) }
            }
        }
    }
}

private fun totauxDe(etat: Etat, p: Periode) =
    etat.appareil.mesTotaux(p.debut.atStartOfDay(zone).toInstant().toEpochMilli(), p.fin.atStartOfDay(zone).toInstant().toEpochMilli())

@Composable
private fun Etiquette(cf: CouleursFil, texte: String) =
    Text(texte, Modifier.padding(start = 16.dp, end = 16.dp, top = 10.dp, bottom = 6.dp), color = cf.gris, fontSize = 13.sp)

@Composable
private fun Resume(cf: CouleursFil, js: List<Journee>) {
    val jours = js.map { it.jour }.distinct().size
    Row(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp).fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(cf.fond)
        .padding(horizontal = 12.dp, vertical = 10.dp), verticalAlignment = Alignment.Bottom) {
        Text(hmEspace(js.sumOf { it.surSiteMin }), color = cf.texte, fontSize = 18.sp, fontWeight = FontWeight.Bold, style = tnum)
        Text("sur site · $jours jour${if (jours > 1) "s" else ""} · ${js.size} pointage${if (js.size > 1) "s" else ""}",
            Modifier.padding(start = 6.dp), color = cf.gris, fontSize = 14.sp, style = tnum)
    }
}

@Composable
private fun Radio(cf: CouleursFil, titre: String, detail: String, actif: Boolean, choisir: () -> Unit) {
    Box(Modifier.fillMaxWidth().padding(top = 2.dp).height(1.dp).background(cf.trait))
    Row(Modifier.fillMaxWidth().clickable(onClick = choisir).padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.size(20.dp).border(2.dp, if (actif) Orange else cf.placeholder, CircleShape), contentAlignment = Alignment.Center) {
            if (actif) Box(Modifier.size(10.dp).background(Orange, CircleShape))
        }
        Column {
            Text(titre, color = cf.texte, fontSize = 15.sp)
            Text(detail, color = cf.gris, fontSize = 13.sp)
        }
    }
}
