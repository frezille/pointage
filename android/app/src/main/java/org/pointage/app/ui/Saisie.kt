@file:OptIn(ExperimentalMaterial3Api::class)

package org.pointage.app.ui

import android.app.TimePickerDialog
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import org.pointage.app.Etat
import org.pointage.app.Vue
import uniffi.pointage_ffi.Journee
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime

/**
 * Saisie d'une journée (ADR 0003) : départ, retour, trajets et pause. Le temps
 * sur site est calculé en direct, jamais saisi. Avec `corrige`, la saisie
 * remplace une journée existante par un événement `correction`.
 */
@Composable
fun Saisie(etat: Etat, canal: String, corrige: Journee?) {
    val heureDe = { ms: Long -> Instant.ofEpochMilli(ms).atZone(zone).toLocalTime().toSecondOfDay() / 60 }
    // Valeurs par défaut : la dernière journée de l'appareil, sinon 7h30–17h00 depuis le dépôt.
    val modele = corrige ?: etat.appareil.mesJournees().lastOrNull()
    var jour by rememberSaveable { mutableStateOf(corrige?.jour ?: LocalDate.now().toString()) }
    var depart by rememberSaveable { mutableIntStateOf(corrige?.let { heureDe(it.depart) } ?: (7 * 60 + 30)) }
    var retour by rememberSaveable { mutableIntStateOf(corrige?.let { heureDe(it.retour) } ?: (17 * 60)) }
    var lieuDepart by rememberSaveable { mutableStateOf(modele?.lieuDepart ?: "atelier") }
    var lieuRetour by rememberSaveable { mutableStateOf(modele?.lieuRetour ?: "atelier") }
    var aller by rememberSaveable { mutableIntStateOf(modele?.trajetAllerMin?.toInt() ?: 30) }
    var retourMin by rememberSaveable { mutableIntStateOf(modele?.trajetRetourMin?.toInt() ?: 30) }
    var pause by rememberSaveable { mutableIntStateOf(modele?.pauseMin?.toInt() ?: 45) }
    var motif by rememberSaveable { mutableStateOf("") }

    val d = LocalDate.parse(jour)
    val instant = { min: Int, lendemain: Boolean ->
        d.plusDays(if (lendemain) 1 else 0).atTime(LocalTime.ofSecondOfDay(min * 60L)).atZone(zone).toInstant().toEpochMilli()
    }
    val lendemain = retour <= depart
    val amplitude = (if (lendemain) retour + 1440 else retour) - depart
    val surSite = amplitude - aller - retourMin - pause
    val chantier = etat.chantiers().firstOrNull { it.id == canal }

    Scaffold(topBar = {
        BarreHaute(if (corrige != null) "Corriger le pointage" else "Nouveau pointage", chantier?.client,
            { etat.vue = Vue.Fil(canal) }, etat)
    }) { p ->
        Column(
            Modifier.padding(p).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Champ("Jour") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Pas("−") { jour = d.minusDays(1).toString() }
                    Text(jourLong(d), Modifier.weight(1f).padding(horizontal = 8.dp), fontSize = 18.sp,
                        fontWeight = FontWeight.SemiBold)
                    Pas("+") { jour = d.plusDays(1).toString() }
                }
            }
            Champ("Départ") {
                Heure(depart) { depart = it }
                Lieux(lieuDepart) { lieuDepart = it; if (corrige == null) lieuRetour = it }
            }
            Champ("Retour") {
                Heure(retour) { retour = it }
                Lieux(lieuRetour) { lieuRetour = it }
            }
            Champ("Durées") {
                Duree("Trajet aller", aller) { aller = it }
                Duree("Trajet retour", retourMin) { retourMin = it }
                Duree("Pause", pause) { pause = it }
            }
            Surface(shape = RoundedCornerShape(16.dp), color = FondOrange, contentColor = Color(0xFF141821),
                border = BorderStroke(2.dp, Orange)) {
                Row(Modifier.fillMaxWidth().padding(14.dp), verticalAlignment = Alignment.Bottom) {
                    Column(Modifier.weight(1f)) {
                        Text("Temps sur site", fontSize = 13.sp)
                        Text(if (surSite > 0) hm(surSite.toLong()) else "—", fontSize = 36.sp, fontWeight = FontWeight.Bold)
                    }
                    Column(horizontalAlignment = Alignment.End) {
                        Text("Amplitude", fontSize = 13.sp)
                        Text(hm(amplitude.toLong()), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
            if (lendemain) Text("Retour avant le départ : compté le lendemain.", color = MaterialTheme.colorScheme.error)
            if (surSite <= 0) Text("Trajets et pause dépassent l'amplitude.", color = MaterialTheme.colorScheme.error)
            if (corrige != null) OutlinedTextField(motif, { motif = it }, Modifier.fillMaxWidth(),
                label = { Text("Motif de la correction") })
            etat.message?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Button(
                onClick = {
                    val corps = JSONObject()
                        .put("canal", canal).put("jour", jour)
                        .put("depart", JSONObject().put("heure", instant(depart, false)).put("lieu", lieuDepart))
                        .put("retour", JSONObject().put("heure", instant(retour, lendemain)).put("lieu", lieuRetour))
                        .put("trajet_aller_min", aller).put("trajet_retour_min", retourMin).put("pause_min", pause)
                        .put("apercu", "Pointage ${hm(surSite.toLong())} sur site")
                    val fini = { etat.vue = Vue.Fil(canal) }
                    if (corrige == null) etat.emettre("pointage.journee", corps, fini)
                    else etat.emettre("correction",
                        JSONObject().put("ref", corrige.hash).put("motif", motif.trim()).put("remplace", corps), fini)
                },
                enabled = surSite > 0 && !etat.occupe && (corrige == null || motif.isNotBlank()),
                modifier = Modifier.fillMaxWidth().height(56.dp),
                shape = RoundedCornerShape(16.dp),
            ) { Text(if (corrige != null) "Corriger" else "Publier dans le fil", fontSize = 17.sp) }
        }
    }
}

@Composable
private fun Champ(titre: String, contenu: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(titre, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurfaceVariant)
        contenu()
    }
}

/** Heure en minutes depuis minuit, choisie avec l'horloge d'Android. */
@Composable
private fun Heure(min: Int, changer: (Int) -> Unit) {
    val ctx = LocalContext.current
    OutlinedButton(
        { TimePickerDialog(ctx, { _, h, m -> changer(h * 60 + m) }, min / 60, min % 60, true).show() },
        Modifier.fillMaxWidth().height(56.dp), shape = RoundedCornerShape(12.dp),
    ) { Text(hm(min.toLong()), fontSize = 22.sp, fontWeight = FontWeight.SemiBold) }
}

@Composable
private fun Lieux(choisi: String, changer: (String) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        LIEUX.entries.forEachIndexed { i, (k, l) ->
            SegmentedButton(
                selected = choisi == k, onClick = { changer(k) },
                shape = SegmentedButtonDefaults.itemShape(i, LIEUX.size),
            ) { Text(l, fontSize = 13.sp, maxLines = 1) }
        }
    }
}

@Composable
private fun Duree(titre: String, min: Int, changer: (Int) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(titre, Modifier.weight(1f))
        Pas("−") { changer((min - 5).coerceAtLeast(0)) }
        Text("$min min", Modifier.width(88.dp), fontSize = 20.sp, fontWeight = FontWeight.SemiBold,
            textAlign = androidx.compose.ui.text.style.TextAlign.Center)
        Pas("+") { changer((min + 5).coerceAtMost(600)) }
    }
}

/** Gros bouton rond, utilisable avec des gants. */
@Composable
private fun Pas(signe: String, action: () -> Unit) {
    FilledTonalButton(action, Modifier.size(52.dp), shape = RoundedCornerShape(26.dp),
        contentPadding = ButtonDefaults.TextButtonContentPadding) { Text(signe, fontSize = 22.sp) }
}
