@file:OptIn(ExperimentalMaterial3Api::class)

package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.pointage.app.Etat
import org.pointage.app.Vue

/** Un client sans nom regroupe les chantiers à corriger (ADR 0022). */
private fun nomClient(nom: String) = nom.ifBlank { "Sans client" }

private fun pluriel(n: Int, un: String, plusieurs: String) = if (n == 1) "1 $un" else "$n $plusieurs"

/** Onglet Clients : chaque client avec ses machines et son dernier chantier (ADR 0022). */
@Composable
fun Clients(etat: Etat) {
    val liste = remember(etat.vue, etat.chantiers().size) { etat.clients() }
    Scaffold(
        topBar = { BarreHaute("Clients", etat.entreprise, null, etat, engrenage = { etat.vue = Vue.Parametres(etat.vue) }) },
        bottomBar = { BarreBasse(etat) },
        containerColor = couleursFil().fond,
    ) { p ->
        LazyColumn(Modifier.padding(p)) {
            if (liste.isEmpty()) item { Text("Aucun client : ils apparaissent avec les chantiers.", Modifier.padding(16.dp)) }
            items(liste, key = { it.nom }) { c ->
                Ligne(
                    titre = nomClient(c.nom),
                    detail = "${pluriel(c.machines.toInt(), "machine", "machines")} · dernier chantier ${jourCourt(c.derniereTs)}",
                    droite = pluriel(c.chantiers.toInt(), "chantier", "chantiers"),
                    initiale = nomClient(c.nom).take(1).uppercase(),
                ) { etat.vue = Vue.Client(c.nom) }
            }
        }
    }
}

/** Un client : ses machines, puis ses chantiers. */
@Composable
fun ClientPage(etat: Etat, client: String) {
    val cf = couleursFil()
    val machines = remember(client, etat.vue) { etat.machinesDuClient(client) }
    val chantiers = remember(client, etat.vue) { etat.interventions(client, null) }
    Scaffold(
        topBar = { BarreHaute(nomClient(client), "Client", { etat.retour() }, etat) },
        bottomBar = { BarreBasse(etat) },
        containerColor = cf.fond,
    ) { p ->
        LazyColumn(Modifier.padding(p)) {
            item { Titre("Machines") }
            if (machines.isEmpty()) item { Text("Aucune machine : ajoute-les depuis un chantier (ⓘ).", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = cf.gris) }
            items(machines, key = { "m" + it.nom }) { m ->
                Ligne(
                    titre = m.nom,
                    detail = "dernière intervention ${jourCourt(m.derniereTs)}",
                    droite = pluriel(m.interventions.toInt(), "inter", "inters"),
                    picto = true,
                ) { etat.vue = Vue.Machine(client, m.nom) }
            }
            item { Titre("Chantiers") }
            items(chantiers, key = { "c" + it.canal }) { i -> LigneIntervention(etat, i) }
        }
    }
}

/** Une machine : l'historique de ses interventions, la plus récente d'abord. */
@Composable
fun MachinePage(etat: Etat, client: String, machine: String) {
    val cf = couleursFil()
    val liste = remember(client, machine, etat.vue) { etat.interventions(client, machine) }
    val fiche = remember(client, machine, etat.vue) { etat.ficheMachine(client, machine) }
    Scaffold(
        topBar = { BarreHaute(machine, nomClient(client), { etat.retour() }, etat) },
        bottomBar = { BarreBasse(etat) },
        containerColor = cf.fond,
    ) { p ->
        LazyColumn(Modifier.padding(p)) {
            item { FicheMachineCarte(fiche) }
            item { Titre("Historique") }
            items(liste, key = { it.canal }) { i -> LigneIntervention(etat, i) }
        }
    }
}

/** Dernières valeurs connues, tirées des rapports d'intervention ; rien à saisir ici. */
@Composable
private fun FicheMachineCarte(f: uniffi.pointage_ffi.FicheMachine) {
    val cf = couleursFil()
    val lignes = listOfNotNull(
        f.marque.takeIf { it.isNotBlank() }?.let { "Marque / modèle" to it },
        f.numeroSerie.takeIf { it.isNotBlank() }?.let { "N° de série" to it },
        f.compteur?.let { "Compteur (dernier relevé)" to "${valeurTexte(it)} h · ${jourCourt(f.ts)}" },
    )
    Column(Modifier.padding(16.dp, 10.dp).fillMaxWidth().background(cf.champ, androidx.compose.foundation.shape.RoundedCornerShape(14.dp)).padding(14.dp)) {
        Text("Fiche machine", color = cf.texte, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
        if (lignes.isEmpty()) Text("Marque, n° de série et compteur viennent des rapports d'intervention.", color = cf.gris, fontSize = 14.sp)
        for ((k, v) in lignes) Row(Modifier.fillMaxWidth().padding(top = 4.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(k, color = cf.gris, fontSize = 14.sp)
            Text(v, color = cf.texte, fontSize = 14.sp)
        }
    }
}

@Composable
private fun LigneIntervention(etat: Etat, i: uniffi.pointage_ffi.InterventionResume) {
    val cf = couleursFil()
    Column(Modifier.fillMaxWidth().alpha(if (i.cloture) 0.55f else 1f).clickable { etat.vue = Vue.Fil(i.canal) }.padding(horizontal = 16.dp, vertical = 10.dp)) {
        Text("${jourCourt(i.ts)} · ${etat.nom(i.auteur)}${if (i.cloture) " · clôturé" else ""}", color = cf.gris, fontSize = 12.sp)
        Text(i.motif.ifBlank { "Sans motif" }, color = cf.texte, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
    HorizontalDivider(color = cf.trait)
}

@Composable
private fun Titre(texte: String) {
    Text(texte, Modifier.padding(start = 16.dp, top = 14.dp, end = 16.dp, bottom = 6.dp), color = couleursFil().gris, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
}

@Composable
private fun Ligne(titre: String, detail: String, droite: String, initiale: String = "", picto: Boolean = false, ouvrir: () -> Unit) {
    val cf = couleursFil()
    Row(Modifier.fillMaxWidth().clickable(onClick = ouvrir).padding(horizontal = 16.dp, vertical = 12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(44.dp).background(cf.avatar, CircleShape), contentAlignment = Alignment.Center) {
            if (picto) Icon(Pictos.machine, null, Modifier.size(22.dp), tint = cf.initiale)
            else Text(initiale, color = cf.initiale, fontWeight = FontWeight.SemiBold)
        }
        Column(Modifier.weight(1f)) {
            Text(titre, color = cf.texte, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(detail, color = cf.gris, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(droite, color = cf.gris, fontSize = 12.sp)
    }
    HorizontalDivider(color = cf.trait)
}
