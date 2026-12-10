package org.pointage.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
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
            is Vue.Fil -> Fil(etat, v.canal)
            is Vue.Saisie -> Saisie(etat, v.canal, v.corrige)
        }
        BackHandler(enabled = etat.vue != Vue.Chantiers) {
            etat.vue = when (val v = etat.vue) {
                is Vue.Saisie -> Vue.Fil(v.canal)
                else -> Vue.Chantiers
            }
        }
    }
}

/** Barre basse : Chantiers et Semaine, comme dans la maquette. */
@Composable
fun BarreBasse(etat: Etat) {
    NavigationBar {
        NavigationBarItem(
            selected = etat.vue == Vue.Chantiers, onClick = { etat.vue = Vue.Chantiers },
            icon = { Icon(Pictos.chat, null) }, label = { Text("Chantiers") },
        )
        NavigationBarItem(
            selected = etat.vue == Vue.Semaine, onClick = { etat.vue = Vue.Semaine },
            icon = { Icon(Pictos.semaine, null) }, label = { Text("Semaine") },
        )
    }
}
