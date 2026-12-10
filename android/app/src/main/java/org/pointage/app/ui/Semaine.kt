package org.pointage.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.pointage.app.Etat
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.temporal.TemporalAdjusters

/** Mes heures de la semaine, d'après mes journées (corrections appliquées). */
@Composable
fun Semaine(etat: Etat) {
    var lundi by rememberSaveable {
        mutableStateOf(LocalDate.now().with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY)).toString())
    }
    val debut = LocalDate.parse(lundi)
    val ms = { d: LocalDate -> d.atStartOfDay(zone).toInstant().toEpochMilli() }
    val t = etat.appareil.mesTotaux(ms(debut), ms(debut.plusDays(7)))
    val journees = etat.appareil.mesJournees().filter {
        val j = LocalDate.parse(it.jour); !j.isBefore(debut) && j.isBefore(debut.plusDays(7))
    }
    val noms = etat.chantiers().associate { it.id to it.client }
    Scaffold(
        topBar = { BarreHaute("Ma semaine", "du ${jourLong(debut)}", null, etat) },
        bottomBar = { BarreBasse(etat) },
    ) { p ->
        LazyColumn(Modifier.padding(p).padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            item {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    TextButton({ lundi = debut.minusWeeks(1).toString() }) { Text("‹ Précédente") }
                    Text("", Modifier.weight(1f))
                    TextButton({ lundi = debut.plusWeeks(1).toString() }) { Text("Suivante ›") }
                }
            }
            item {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Total("Sur site", t.surSite, true, Modifier.weight(1f))
                        Total("Trajets dépôt", t.trajetAtelier, false, Modifier.weight(1f))
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Total("Trajets domicile", t.trajetDomicile, false, Modifier.weight(1f))
                        Total("Pauses", t.pause, false, Modifier.weight(1f))
                    }
                    if (t.trajetAutre > 0) Total("Trajets autres (à qualifier)", t.trajetAutre, false, Modifier.fillMaxWidth())
                }
            }
            if (journees.isEmpty()) item { Text("Rien de pointé cette semaine.", Modifier.padding(vertical = 16.dp)) }
            items(journees, key = { it.hash }) { j ->
                Column(Modifier.padding(vertical = 10.dp)) {
                    Row(verticalAlignment = Alignment.Bottom) {
                        Text(jourCourt(j.depart), Modifier.weight(0.3f), fontWeight = FontWeight.SemiBold)
                        Text(noms[j.canal] ?: "Chantier", Modifier.weight(0.5f), color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(hm(j.surSiteMin), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                    }
                    Text(
                        "${LIEUX[j.lieuDepart]} ${heure(j.depart)} → ${LIEUX[j.lieuRetour]?.lowercase()} ${heure(j.retour)}" +
                            " · trajets ${j.trajetAllerMin + j.trajetRetourMin} min · pause ${j.pauseMin} min" +
                            if (j.corrige) " · corrigé" else "",
                        fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                HorizontalDivider()
            }
            item {
                Text("Les trajets sont qualifiés à l'export selon le lieu ; l'appli ne garde que les faits.",
                    Modifier.padding(vertical = 12.dp), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun Total(titre: String, min: Long, accent: Boolean, modifier: Modifier) {
    Surface(
        modifier, shape = RoundedCornerShape(14.dp),
        color = if (accent) FondOrange else MaterialTheme.colorScheme.surfaceVariant,
        contentColor = if (accent) androidx.compose.ui.graphics.Color(0xFF141821) else MaterialTheme.colorScheme.onSurfaceVariant,
        border = if (accent) BorderStroke(2.dp, Orange) else null,
    ) {
        Column(Modifier.padding(12.dp)) {
            Text(titre, fontSize = 13.sp)
            Text(hm(min), fontSize = 24.sp, fontWeight = FontWeight.Bold)
        }
    }
}
