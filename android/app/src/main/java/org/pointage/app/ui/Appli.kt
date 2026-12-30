package org.pointage.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.dp
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import org.pointage.app.Etat
import org.pointage.app.Vue

@Composable
fun Appli(etat: Etat) {
    Theme {
        if (!etat.membre) return@Theme Accueil(etat)
        when (val v = etat.vue) {
            Vue.Chantiers -> Chantiers(etat)
            Vue.Semaine -> Semaine(etat)
            Vue.Equipe -> Equipe(etat)
            Vue.Clients -> Clients(etat)
            is Vue.Client -> ClientPage(etat, v.nom)
            is Vue.Formulaire -> FormulaireEcran(etat, v.canal)
            is Vue.Machine -> MachinePage(etat, v.client, v.nom)
            is Vue.Parametres -> Parametres(etat, v.depuis)
            Vue.NouveauChantier -> NouveauChantier(etat)
            is Vue.Fil -> Fil(etat, v.canal)
            is Vue.Saisie -> Saisie(etat, v.canal, v.corrige, v.jour)
        }
        BackHandler(enabled = etat.vue != Vue.Chantiers) { etat.retour() }
    }
}

/** Barre basse : Chantiers, Clients, Semaine et Équipe, aux couleurs de la maquette (pas de NavigationBar Material). */
@Composable
fun BarreBasse(etat: Etat) {
    val cf = couleursFil()
    val total = etat.chantiers().sumOf { etat.nonLus(it.id) }
    Row(Modifier.fillMaxWidth().background(cf.barreBasse).navigationBarsPadding()) {
        Onglet("Chantiers", Pictos.chat, etat.vue == Vue.Chantiers, total, Modifier.weight(1f)) { etat.onglet(Vue.Chantiers) }
        Onglet("Clients", Pictos.clients, etat.vue is Vue.Clients || etat.vue is Vue.Client || etat.vue is Vue.Machine, 0, Modifier.weight(1f)) { etat.onglet(Vue.Clients) }
        Onglet("Semaine", Pictos.semaine, etat.vue == Vue.Semaine, 0, Modifier.weight(1f)) { etat.onglet(Vue.Semaine) }
        Onglet("Équipe", Pictos.equipe, etat.vue == Vue.Equipe, 0, Modifier.weight(1f)) { etat.onglet(Vue.Equipe) }
    }
}

@Composable
private fun Onglet(nom: String, icone: ImageVector, actif: Boolean, pastille: Int, modifier: Modifier, ouvrir: () -> Unit) {
    val cf = couleursFil()
    val couleur = if (actif) cf.texte else cf.gris
    Column(modifier.clickable(onClick = ouvrir).padding(vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Icon(icone, null, Modifier.size(24.dp), tint = couleur)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(nom, color = couleur, fontSize = 13.sp, fontWeight = if (actif) FontWeight.Bold else FontWeight.Normal)
            if (pastille > 0) {
                Text(
                    pastille.toString(),
                    Modifier.padding(start = 4.dp).defaultMinSize(minWidth = 16.dp).height(16.dp)
                        .background(Orange, RoundedCornerShape(8.dp)).padding(horizontal = 4.dp),
                    color = Color.White, fontSize = 11.sp, lineHeight = 16.sp, textAlign = TextAlign.Center,
                )
            }
        }
    }
}
