@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)

package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import org.json.JSONObject
import org.pointage.app.Etat
import org.pointage.app.Vue

/**
 * Remplissage d'un formulaire (ADR 0022) : l'écran est construit d'après le modèle
 * (champs, types, options), rien n'est propre à un formulaire. La machine se choisit
 * parmi les équipements du chantier. Le cœur contrôle l'envoi.
 */
@Composable
fun FormulaireEcran(etat: Etat, canal: String) {
    val cf = couleursFil()
    val modele = remember { etat.modelesFormulaires().firstOrNull() }
    val machines = etat.fiches[canal]?.equipements.orEmpty()
    val chantier = etat.chantiers().firstOrNull { it.id == canal }
    val saisies = remember { mutableStateMapOf<String, String>() }
    val cochees = remember { mutableStateMapOf<String, Set<String>>() }
    val machine = remember { mutableStateMapOf<String, String>() }
    val champs = modele?.optJSONArray("champs") ?: JSONArray()
    val liste = (0 until champs.length()).map { champs.getJSONObject(it) }
    val manque = liste.any { it.optBoolean("obligatoire") && saisies[it.optString("id")].isNullOrBlank() }
    Scaffold(
        topBar = { BarreHaute(modele?.optString("nom") ?: "Formulaire", chantier?.client, { etat.retour() }, etat, synchro = false) },
        containerColor = cf.fond,
    ) { p ->
        Column(Modifier.padding(p).fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            if (modele == null) Text("Aucun formulaire disponible.")
            if (machines.isNotEmpty()) Section("Machine") {
                Choix(machines, machine["m"]) { nom ->
                    machine["m"] = nom
                    // Marque et n° de série se préremplissent d'après les rapports précédents de cette machine.
                    val f = etat.ficheMachine(etat.fiches[canal]?.client ?: chantier?.client.orEmpty(), nom)
                    if (saisies["marque"].isNullOrBlank() && f.marque.isNotBlank()) saisies["marque"] = f.marque
                    if (saisies["numero_serie"].isNullOrBlank() && f.numeroSerie.isNotBlank()) saisies["numero_serie"] = f.numeroSerie
                }
            }
            for (c in liste) {
                val id = c.optString("id")
                val libelle = c.optString("libelle") + if (c.optBoolean("obligatoire")) " *" else ""
                when (c.optString("type")) {
                    "choix" -> Section(libelle) { Choix(options(c), saisies[id]) { saisies[id] = it } }
                    "cases" -> Section(libelle) {
                        for (o in options(c)) {
                            val on = o in (cochees[id] ?: emptySet())
                            Row(
                                Modifier.fillMaxWidth().clickable { cochees[id] = if (on) (cochees[id] ?: emptySet()) - o else (cochees[id] ?: emptySet()) + o }.padding(vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Text(if (on) "☑" else "☐", fontSize = 22.sp, color = if (on) Cobalt else cf.gris)
                                Text(o, color = cf.texte, fontSize = 16.sp)
                            }
                        }
                    }
                    "texte_long" -> Champ(saisies[id].orEmpty(), { saisies[id] = it.take(2000) }, libelle = libelle, uneLigne = false, lignesMax = 6)
                    "nombre" -> Champ(saisies[id].orEmpty(), { saisies[id] = it.filter { ch -> ch.isDigit() || ch == '.' || ch == ',' }.take(12) }, libelle = libelle)
                    else -> Champ(saisies[id].orEmpty(), { saisies[id] = it.take(200) }, libelle = libelle, indice = if (c.optString("type") == "date") "AAAA-MM-JJ" else null)
                }
            }
            etat.message?.let { Text(it, color = androidx.compose.material3.MaterialTheme.colorScheme.error) }
            Button(
                {
                    val v = JSONObject()
                    for (c in liste) {
                        val id = c.optString("id")
                        when (c.optString("type")) {
                            "cases" -> cochees[id]?.let { if (it.isNotEmpty()) v.put(id, JSONArray(options(c).filter { o -> o in it })) }
                            "nombre" -> saisies[id]?.replace(',', '.')?.toDoubleOrNull()?.let { v.put(id, it) }
                            else -> saisies[id]?.trim()?.takeIf { it.isNotEmpty() }?.let { v.put(id, it) }
                        }
                    }
                    etat.envoyerFormulaire(canal, modele!!.optString("id"), machine["m"], v) { etat.retour() }
                },
                Modifier.fillMaxWidth().height(52.dp), enabled = modele != null && !manque && !etat.occupe,
                shape = RoundedCornerShape(26.dp),
                colors = ButtonDefaults.buttonColors(containerColor = Orange, contentColor = Color.White),
            ) { Text("Envoyer dans le fil", fontWeight = FontWeight.Bold, fontSize = 16.sp) }
        }
    }
}

private fun options(c: JSONObject): List<String> {
    val l = c.optJSONArray("options") ?: return emptyList()
    return (0 until l.length()).map { l.optString(it) }
}

@Composable
private fun Section(titre: String, contenu: @Composable () -> Unit) {
    Column {
        Text(titre, Modifier.padding(start = 4.dp, bottom = 6.dp), color = couleursFil().gris, fontSize = 13.sp)
        contenu()
    }
}

/** Choix unique parmi les options du modèle. */
@Composable
private fun Choix(options: List<String>, choisi: String?, choisir: (String) -> Unit) {
    val cf = couleursFil()
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (o in options) {
            val on = o == choisi
            Text(
                o,
                Modifier.background(if (on) Cobalt else cf.champ, RoundedCornerShape(22.dp)).clickable { choisir(o) }
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                color = if (on) Color.White else cf.texte, fontSize = 15.sp,
            )
        }
    }
}
