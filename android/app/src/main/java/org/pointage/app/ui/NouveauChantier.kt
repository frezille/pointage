package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.pointage.app.Etat
import org.pointage.app.Vue

private val MOTIFS = listOf("Dépannage", "Maintenance", "Installation", "Mise en service")

/** Écran plein de création d'un chantier : client (obligatoire, avec suggestions), équipement, motif. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun NouveauChantier(etat: Etat) {
    val cf = couleursFil()
    var client by remember { mutableStateOf("") }
    var equipement by remember { mutableStateOf("") }
    var motif by remember { mutableStateOf("") }
    val saisie = client.trim().lowercase()
    val suggestions = if (saisie.isEmpty()) emptyList() else
        etat.clientsConnus().filter { it.lowercase().contains(saisie) && it.lowercase() != saisie }
    val actif = client.isNotBlank() && !etat.occupe
    Scaffold(
        topBar = { BarreHaute("Nouveau chantier", null, { etat.vue = Vue.Chantiers }, etat, synchro = false) },
        containerColor = cf.fond,
        bottomBar = {
            Box(
                Modifier.fillMaxWidth().background(cf.saisie)
                    .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime))
                    .padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 16.dp),
            ) {
                Box(
                    Modifier.fillMaxWidth().height(52.dp).clip(RoundedCornerShape(26.dp))
                        .background(if (actif) Orange else cf.creerOff)
                        .clickable(enabled = actif) { etat.creerChantier(client, equipement, motif) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text("Créer", color = if (actif) Color.White else cf.creerOffTexte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        },
    ) { p ->
        Column(
            Modifier.padding(p).fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 18.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            Column {
                Champ("Client", client, "Nom du client") { client = it }
                if (suggestions.isNotEmpty()) {
                    Column(Modifier.padding(top = 4.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(cf.champ)) {
                        suggestions.forEachIndexed { i, nom ->
                            if (i > 0) HorizontalDivider(color = cf.trait)
                            Text(
                                buildAnnotatedString {
                                    append(nom)
                                    withStyle(SpanStyle(color = cf.gris)) { append(" · déjà connu") }
                                },
                                Modifier.fillMaxWidth().clickable { client = nom }.padding(horizontal = 14.dp, vertical = 11.dp),
                                color = cf.texte, fontSize = 15.sp,
                            )
                        }
                    }
                }
            }
            Champ("Équipement", equipement, "Machine, ligne, armoire…") { equipement = it }
            Column {
                Libelle("Motif")
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    MOTIFS.forEach { m ->
                        val on = motif == m
                        Box(
                            Modifier.defaultMinSize(minHeight = 36.dp).clip(RoundedCornerShape(18.dp))
                                .background(if (on) cf.puceActive else cf.champ)
                                .clickable { motif = if (on) "" else m }.padding(horizontal = 14.dp, vertical = 8.dp),
                            contentAlignment = Alignment.Center,
                        ) { Text(m, color = if (on) cf.texte else cf.gris, fontSize = 14.sp) }
                    }
                }
                Box(Modifier.padding(top = 8.dp)) { ChampPlein(motif, "Ou décris-le") { motif = it } }
            }
        }
    }
}

@Composable
private fun Libelle(texte: String) =
    Text(texte, Modifier.padding(start = 4.dp, bottom = 6.dp), color = couleursFil().gris, fontSize = 13.sp)

@Composable
private fun Champ(libelle: String, valeur: String, indice: String, change: (String) -> Unit) {
    Column {
        Libelle(libelle)
        ChampPlein(valeur, indice, change)
    }
}

/** Champ rempli sans contour ; un contour apparaît au focus. */
@Composable
private fun ChampPlein(valeur: String, indice: String, change: (String) -> Unit) {
    val cf = couleursFil()
    var focus by remember { mutableStateOf(false) }
    BasicTextField(
        valeur, { change(it.take(200)) },
        Modifier.fillMaxWidth().onFocusChanged { focus = it.isFocused }
            .clip(RoundedCornerShape(14.dp)).background(cf.champ)
            .then(if (focus) Modifier.border(2.dp, cf.contourFocus, RoundedCornerShape(14.dp)) else Modifier),
        singleLine = true,
        textStyle = TextStyle(color = cf.texte, fontSize = 16.sp),
        cursorBrush = SolidColor(cf.texte),
        decorationBox = { interieur ->
            Box(Modifier.padding(horizontal = 14.dp, vertical = 13.dp)) {
                if (valeur.isEmpty()) Text(indice, color = cf.placeholder, fontSize = 16.sp)
                interieur()
            }
        },
    )
}
