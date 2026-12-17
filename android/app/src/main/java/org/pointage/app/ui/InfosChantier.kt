package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.pointage.app.Chantier
import org.pointage.app.Etat

/**
 * Feuille « infos du chantier » : client, motif, équipements. Sur un chantier
 * ouvert, tout membre de terrain y ajoute un équipement (ADR 0019) : l'ajout est
 * publié aussitôt et s'affiche dans le fil. Pas de retrait.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun InfosChantier(etat: Etat, chantier: Chantier, fermer: () -> Unit) {
    val cf = couleursFil()
    val actuels = etat.equipements[chantier.id].orEmpty()
    var saisie by remember { mutableStateOf("") }
    val propositions = remember(saisie, actuels) { etat.suggestionsEquipements(chantier.client, saisie, actuels) }
    val motif = etat.evenements.firstOrNull { it.optString("hash") == chantier.id }
        ?.optJSONObject("corps")?.optString("motif").orEmpty()
    ModalBottomSheet(
        onDismissRequest = fermer, containerColor = cf.feuille, scrimColor = cf.voile,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp),
        dragHandle = { Box(Modifier.padding(top = 10.dp, bottom = 12.dp).size(36.dp, 4.dp).background(cf.interrupteurOff, RoundedCornerShape(2.dp))) },
    ) {
        Column(Modifier.navigationBarsPadding().imePadding().padding(start = 16.dp, end = 16.dp, bottom = 20.dp)) {
            Text(chantier.client, color = cf.texte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            if (motif.isNotBlank()) Text(motif, color = cf.gris, fontSize = 13.sp)
            Text("Équipements", Modifier.padding(start = 4.dp, top = 16.dp, bottom = 6.dp), color = cf.gris, fontSize = 13.sp)
            if (chantier.clos) {
                if (actuels.isEmpty()) Text("Aucun", color = cf.gris, fontSize = 15.sp)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    actuels.forEach { Text(it, Modifier.background(cf.puceActive, RoundedCornerShape(16.dp)).padding(horizontal = 12.dp, vertical = 6.dp), color = cf.texte, fontSize = 14.sp) }
                }
            } else {
                ChampEtiquettes(
                    liste = emptyList(), saisie = saisie, suggestions = propositions,
                    changeSaisie = { saisie = it },
                    ajouter = { t ->
                        val apres = etat.ajouterEtiquette(chantier.client, actuels, t)
                        val neufs = apres.drop(actuels.size)
                        if (neufs.isNotEmpty()) { etat.ajouterEquipements(chantier.id, neufs); fermer() }
                        saisie = ""
                    },
                    retirer = {}, indice = "Ajouter un équipement", client = chantier.client, fixes = actuels,
                )
                Text("L'ajout s'affiche dans le fil.", Modifier.padding(start = 4.dp, top = 4.dp), color = cf.gris, fontSize = 12.sp)
            }
        }
    }
}
