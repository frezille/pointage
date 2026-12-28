package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.pointage.app.Chantier
import org.pointage.app.Etat

/** Orange foncé du lien « Clôturer », comme dans la maquette. */
private val OrangeFonce = Color(0xFFC2410C)

/**
 * Feuille « infos du chantier » (ADR 0019, ADR 0020) : client (corrigé par un
 * responsable), motif (corrigé par tout membre de terrain), équipements ajoutés.
 * Enregistrer publie ce qui change, le fil le montre. Clôturer et Rouvrir sont
 * en bas, pour un responsable. Un chantier clôturé est en lecture seule.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun InfosChantier(etat: Etat, chantier: Chantier, fermer: () -> Unit) {
    val cf = couleursFil()
    val fiche = etat.fiches[chantier.id]
    val clientActuel = fiche?.client ?: chantier.client
    val motifActuel = fiche?.motif.orEmpty()
    val actuels = fiche?.equipements.orEmpty()
    val responsable = etat.role == "responsable"
    var client by remember { mutableStateOf(clientActuel) }
    var motif by remember { mutableStateOf(motifActuel) }
    var nouveaux by remember { mutableStateOf(listOf<String>()) }
    var nouvelles by remember { mutableStateOf(setOf<String>()) }
    var saisie by remember { mutableStateOf("") }
    val tous = actuels + nouveaux
    val propositions = remember(saisie, tous, client) { etat.suggestionsEquipements(client, saisie, tous) }
    val clientChange = responsable && client.isNotBlank() && client.trim() != clientActuel
    val motifChange = motif.trim() != motifActuel
    val actif = (clientChange || motifChange || nouveaux.isNotEmpty()) && !etat.occupe
    ModalBottomSheet(
        onDismissRequest = fermer, containerColor = cf.feuille, scrimColor = cf.voile,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp),
        dragHandle = { Box(Modifier.padding(top = 10.dp, bottom = 12.dp).size(36.dp, 4.dp).background(cf.interrupteurOff, RoundedCornerShape(2.dp))) },
    ) {
        Column(
            Modifier.navigationBarsPadding().imePadding().verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (chantier.clos) {
                Lecture(clientActuel, motifActuel, actuels)
                if (responsable) Lien("Rouvrir le chantier", cf.texte) { etat.cloturer(chantier.id, false); fermer() }
                return@Column
            }
            Column {
                Libelle("Client")
                if (responsable) Champ(client, { client = it.take(200) })
                else Text(clientActuel, Modifier.padding(horizontal = 4.dp), color = cf.texte, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
            }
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
                Box(Modifier.padding(top = 8.dp)) {
                    Champ(if (motif in MOTIFS) "" else motif, { motif = it.take(200) }, indice = "Ou décris-le")
                }
            }
            Column {
                Libelle("Équipements")
                ChampEtiquettes(
                    liste = nouveaux, saisie = saisie, suggestions = propositions,
                    changeSaisie = { saisie = it },
                    ajouter = { t ->
                        val neuve = etat.suggestionsEquipements(client, t, tous).nouveau
                        val apres = etat.ajouterEtiquette(client, tous, t).drop(actuels.size)
                        if (neuve != null) apres.lastOrNull()?.takeIf { it !in nouveaux }?.let { nouvelles = nouvelles + it }
                        nouveaux = apres
                        saisie = ""
                    },
                    retirer = { i -> nouveaux = nouveaux.filterIndexed { j, _ -> j != i } },
                    indice = "Ajouter", client = client, fixes = actuels, nouvelles = nouvelles,
                )
                Text("Les équipements déjà publiés restent. Chaque changement s'affiche dans le fil.",
                    Modifier.padding(start = 4.dp, top = 4.dp), color = cf.gris, fontSize = 12.sp)
            }
            Box(
                Modifier.fillMaxWidth().height(52.dp).clip(RoundedCornerShape(26.dp))
                    .background(if (actif) Orange else cf.creerOff)
                    .clickable(enabled = actif) {
                        val enPlus = if (saisie.isBlank()) nouveaux else etat.ajouterEtiquette(client, tous, saisie).drop(actuels.size)
                        etat.enregistrerChantier(
                            chantier.id,
                            client.trim().takeIf { clientChange },
                            motif.trim().takeIf { motifChange },
                            enPlus, fermer,
                        )
                    },
                contentAlignment = Alignment.Center,
            ) { Text("Enregistrer", color = if (actif) Color.White else cf.creerOffTexte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold) }
            if (responsable) Lien("Clôturer le chantier", OrangeFonce) { etat.cloturer(chantier.id, true); fermer() }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Lecture(client: String, motif: String, equipements: List<String>) {
    val cf = couleursFil()
    Column {
        Text(client, color = cf.texte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
        Text(listOf(motif, "clôturé").filter { it.isNotBlank() }.joinToString(" · "), color = cf.gris, fontSize = 13.sp)
    }
    Column {
        Libelle("Équipements")
        if (equipements.isEmpty()) Text("Aucun", color = cf.gris, fontSize = 15.sp)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            equipements.forEach {
                Text(it, Modifier.background(cf.puceActive, RoundedCornerShape(16.dp)).padding(horizontal = 12.dp, vertical = 6.dp), color = cf.texte, fontSize = 14.sp)
            }
        }
    }
}

@Composable
private fun Lien(texte: String, couleur: Color, clic: () -> Unit) =
    Text(texte, Modifier.fillMaxWidth().clickable(onClick = clic).padding(vertical = 12.dp), color = couleur, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)

@Composable
private fun Libelle(texte: String) =
    Text(texte, Modifier.padding(start = 4.dp, bottom = 6.dp), color = couleursFil().gris, fontSize = 13.sp)
