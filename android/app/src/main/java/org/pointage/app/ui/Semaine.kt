@file:OptIn(ExperimentalMaterial3Api::class)

package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.pointage.app.Etat
import org.pointage.app.Vue
import uniffi.pointage_ffi.Journee
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.temporal.IsoFields
import java.time.temporal.TemporalAdjusters
import java.util.Locale

private val tnum = TextStyle(fontFeatureSettings = "tnum")
private val fJourListe = DateTimeFormatter.ofPattern("EEE dd", Locale.FRANCE)
private val fJourTitre = DateTimeFormatter.ofPattern("EEE d", Locale.FRANCE)
private val fJourMois = DateTimeFormatter.ofPattern("d MMM", Locale.FRANCE)

/** « 7 h 30 », « 55 min » : durée de la maquette de la semaine. */
private fun duree(min: Long): String = if (min < 60) "$min min" else hmEspace(min)

/** « 7 – 13 déc. » ou « 29 déc. – 4 janv. » quand la semaine chevauche deux mois. */
private fun plage(lundi: LocalDate): String {
    val fin = lundi.plusDays(6)
    return if (lundi.month == fin.month) "${lundi.dayOfMonth} – ${fJourMois.format(fin)}"
    else "${fJourMois.format(lundi)} – ${fJourMois.format(fin)}"
}

/** Mes heures de la semaine, d'après mes journées (corrections appliquées). */
@Composable
fun Semaine(etat: Etat) {
    val cf = couleursFil()
    var lundi by rememberSaveable {
        mutableStateOf(LocalDate.now().with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY)).toString())
    }
    // Jour (AAAA-MM-JJ) pour lequel le choix du chantier est ouvert, null si fermé.
    var choix by rememberSaveable { mutableStateOf<String?>(null) }
    var export by rememberSaveable { mutableStateOf(false) }
    val debut = LocalDate.parse(lundi)
    val ms = { d: LocalDate -> d.atStartOfDay(zone).toInstant().toEpochMilli() }
    val t = etat.appareil.mesTotaux(ms(debut), ms(debut.plusDays(7)))
    val toutes = etat.appareil.mesJournees()
    val parJour = toutes.groupBy { it.jour }
    val noms = etat.chantiers().associate { it.id to it }
    val jours = (0L..6L).map { debut.plusDays(it) }
    val semaine = jours.flatMap { parJour[it.toString()].orEmpty() }

    Scaffold(
        containerColor = cf.fond,
        topBar = { BarreHaute("Ma semaine", null, null, etat, engrenage = { etat.vue = Vue.Parametres(etat.vue) }) },
        bottomBar = { BarreBasse(etat) },
    ) { p ->
        Box(Modifier.padding(p).fillMaxSize()) {
            Column(Modifier.fillMaxSize()) {
                Entete(cf, debut, semaine.size, t.surSite, t.trajetAtelier, t.trajetDomicile, t.trajetAutre, t.pause,
                    { lundi = debut.minusWeeks(1).toString() }, { lundi = debut.plusWeeks(1).toString() })
                LazyColumn(Modifier.weight(1f), contentPadding = androidx.compose.foundation.layout.PaddingValues(bottom = 72.dp)) {
                    jours.forEach { d ->
                        val js = parJour[d.toString()].orEmpty()
                        item(key = "j$d") { EnteteJour(cf, d, js.sumOf { it.surSiteMin }) }
                        if (js.isEmpty()) item(key = "r$d") { Rien(cf) { choix = d.toString() } }
                        else js.forEach { j ->
                            item(key = j.hash) { Pointage(cf, j, noms[j.canal]) { etat.vue = Vue.Fil(j.canal) } }
                        }
                    }
                }
            }
            // L'export reste secondaire : un rond discret à gauche de la pilule Pointer.
            Row(Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 12.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Box(Modifier.size(48.dp).clip(CircleShape).background(cf.champ)
                    .clickable(onClickLabel = "Exporter mes heures") { export = true },
                    contentAlignment = Alignment.Center) {
                    Icon(Pictos.partage, "Exporter mes heures", Modifier.size(20.dp), tint = cf.texte)
                }
                Text(
                    "Pointer", color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.height(48.dp).clip(RoundedCornerShape(24.dp)).background(Orange)
                        .clickable { choix = LocalDate.now().toString() }
                        .padding(horizontal = 22.dp).wrapCentre(),
                )
            }
        }
    }
    if (export) ExporterHeures(etat, debut, toutes) { export = false }
    choix?.let { jour ->
        // Le dernier chantier où j'ai pointé passe en tête.
        val dernier = toutes.maxByOrNull { it.depart }?.canal
        val ouverts = etat.chantiers().filter { !it.clos }.sortedByDescending { it.id == dernier }
        Choix(cf, jour, ouverts, dernier, { choix = null }) { c ->
            choix = null
            etat.vue = Vue.Saisie(c.id, null, jour)
        }
    }
}

/** Centre le texte d'une pilule de hauteur fixe. */
private fun Modifier.wrapCentre(): Modifier = this.then(Modifier.padding(vertical = 12.dp))

@Composable
private fun Entete(
    cf: CouleursFil, lundi: LocalDate, jours: Int, surSite: Long, depot: Long, domicile: Long, autres: Long, pause: Long,
    precedente: () -> Unit, suivante: () -> Unit,
) {
    Column(Modifier.fillMaxWidth().background(cf.bande)) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Bouton("‹", "Semaine précédente", cf, precedente)
                Text(
                    "S${lundi.get(IsoFields.WEEK_OF_WEEK_BASED_YEAR)} · ${plage(lundi)}", Modifier.weight(1f),
                    color = cf.texte, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center,
                )
                Bouton("›", "Semaine suivante", cf, suivante)
            }
            Row(Modifier.fillMaxWidth().padding(top = 6.dp), verticalAlignment = Alignment.Bottom,
                horizontalArrangement = Arrangement.SpaceBetween) {
                Text(hmEspace(surSite), color = cf.texte, fontSize = 28.sp, fontWeight = FontWeight.Bold, style = tnum)
                Text("sur site · $jours jour${if (jours > 1) "s" else ""}", color = cf.gris, fontSize = 13.sp)
            }
            val trajets = "Trajets dépôt ${duree(depot)} · domicile ${duree(domicile)}" +
                if (autres > 0) " · autres ${duree(autres)}" else ""
            Text("$trajets\nPauses ${duree(pause)}", Modifier.padding(top = 2.dp), color = cf.gris, fontSize = 13.sp, style = tnum)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(cf.trait))
    }
}

@Composable
private fun Bouton(texte: String, description: String, cf: CouleursFil, action: () -> Unit) {
    Box(
        Modifier.size(36.dp).clip(CircleShape).clickable(onClickLabel = description, onClick = action),
        contentAlignment = Alignment.Center,
    ) { Text(texte, color = cf.gris, fontSize = 22.sp) }
}

@Composable
private fun EnteteJour(cf: CouleursFil, jour: LocalDate, surSiteMin: Long) {
    Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween) {
        Text(fJourListe.format(jour), color = cf.gris, fontSize = 14.sp)
        if (surSiteMin > 0) Text(hmEspace(surSiteMin), color = cf.texte, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, style = tnum)
    }
}

@Composable
private fun Rien(cf: CouleursFil, pointer: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = pointer).padding(horizontal = 16.dp, vertical = 4.dp)) {
        Text("Rien", color = cf.placeholder, fontSize = 14.sp)
        Text("Pointer", Modifier.padding(start = 6.dp), color = Orange, fontSize = 14.sp)
    }
}

@Composable
private fun Pointage(cf: CouleursFil, j: Journee, chantier: org.pointage.app.Chantier?, ouvrir: () -> Unit) {
    val trajets = j.trajetAllerMin + j.trajetRetourMin
    val pause = if (j.pauseMin > 0) "pause ${duree(j.pauseMin)}" else "sans pause"
    Row(Modifier.padding(start = 16.dp, bottom = 6.dp).height(IntrinsicSize.Min).clickable(onClick = ouvrir)) {
        Box(Modifier.width(3.dp).fillMaxSize().background(Orange))
        Column(Modifier.weight(1f).padding(start = 13.dp, end = 16.dp, top = 8.dp, bottom = 10.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("${heureEspacee(j.depart)} – ${heureEspacee(j.retour)}", color = cf.texte, fontWeight = FontWeight.Bold, style = tnum, maxLines = 1)
                Text(hmEspace(j.surSiteMin), color = cf.texte, fontWeight = FontWeight.SemiBold, style = tnum, maxLines = 1)
            }
            Text(
                (chantier?.let { c -> listOf(c.client, c.detail).filter { it.isNotBlank() }.joinToString(" · ") } ?: "Chantier") +
                    if (j.corrige) " · corrigé" else "",
                color = cf.gris, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            Text("$pause · trajets ${duree(trajets)}", color = cf.gris, fontSize = 13.sp, style = tnum)
        }
    }
}

@Composable
private fun Choix(cf: CouleursFil, jour: String, ouverts: List<org.pointage.app.Chantier>, dernier: String?,
                  fermer: () -> Unit, choisir: (org.pointage.app.Chantier) -> Unit) {
    val d = LocalDate.parse(jour)
    val titre = if (d == LocalDate.now()) "aujourd'hui" else "le ${fJourTitre.format(d)}"
    ModalBottomSheet(
        onDismissRequest = fermer, containerColor = cf.feuille, scrimColor = cf.voile, dragHandle = null,
        shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp),
    ) {
        Column(Modifier.navigationBarsPadding().padding(top = 8.dp, bottom = 12.dp)) {
            Text("Pointer $titre sur quel chantier ?", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = cf.gris, fontSize = 13.sp)
            if (ouverts.isEmpty()) Text("Aucun chantier ouvert", Modifier.padding(16.dp), color = cf.gris, fontSize = 14.sp)
            ouverts.forEach { c ->
                Box(Modifier.fillMaxWidth().height(1.dp).background(cf.trait))
                Row(Modifier.fillMaxWidth().clickable { choisir(c) }.padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Box(Modifier.size(36.dp).background(cf.avatar, CircleShape), contentAlignment = Alignment.Center) {
                        Text(c.client.take(1).uppercase(), color = cf.initiale, fontWeight = FontWeight.SemiBold)
                    }
                    Column(Modifier.weight(1f)) {
                        Text(c.client, color = cf.texte, fontSize = 15.sp)
                        if (c.detail.isNotBlank()) Text(c.detail, color = cf.gris, fontSize = 13.sp)
                    }
                    if (c.id == dernier) Text("dernier", color = cf.gris, fontSize = 13.sp)
                }
            }
        }
    }
}
