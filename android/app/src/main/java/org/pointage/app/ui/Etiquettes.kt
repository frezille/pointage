package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uniffi.pointage_ffi.SuggestionsEquipements

/**
 * Champ à étiquettes des équipements (ADR 0019) : les étiquettes, puis la saisie.
 * Entrée ou virgule ajoute la saisie ; effacer sur une saisie vide retire la dernière
 * étiquette retirable. Les propositions viennent du cœur, seulement celles du client.
 *
 * `fixes` : étiquettes déjà publiées (non retirables), affichées avant `liste`.
 * `nouvelles` : clés des étiquettes à liseré orange (inconnues du client).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ChampEtiquettes(
    liste: List<String>,
    saisie: String,
    suggestions: SuggestionsEquipements,
    changeSaisie: (String) -> Unit,
    ajouter: (String) -> Unit,
    retirer: (Int) -> Unit,
    indice: String,
    client: String,
    modifier: Modifier = Modifier,
    fixes: List<String> = emptyList(),
    nouvelles: Set<String> = emptySet(),
) {
    val cf = couleursFil()
    var focus by remember { mutableStateOf(false) }
    val demande = remember { FocusRequester() }
    val forme = RoundedCornerShape(14.dp)
    val style = TextStyle(color = cf.texte, fontSize = 16.sp, lineHeight = 22.sp)
    Column(modifier) {
        FlowRow(
            Modifier.fillMaxWidth().clip(forme).background(cf.champ)
                .then(if (focus) Modifier.border(2.dp, cf.contourFocus, forme) else Modifier)
                .clickable { demande.requestFocus() }
                .defaultMinSize(minHeight = 48.dp).padding(start = 10.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
            itemVerticalAlignment = Alignment.CenterVertically,
        ) {
            fixes.forEach { Etiquette(it, nouvelle = false, retirer = null) }
            liste.forEachIndexed { i, nom -> Etiquette(nom, nouvelle = nom in nouvelles) { retirer(i) } }
            BasicTextField(
                saisie,
                { t -> if (t.contains(',')) ajouter(t) else changeSaisie(t.take(80)) },
                Modifier.weight(1f).widthIn(min = 120.dp).padding(horizontal = 4.dp, vertical = 5.dp)
                    .focusRequester(demande).onFocusChanged { focus = it.isFocused }
                    .onPreviewKeyEvent {
                        if (it.type == KeyEventType.KeyDown && it.key == Key.Backspace && saisie.isEmpty() && liste.isNotEmpty()) {
                            retirer(liste.lastIndex); true
                        } else false
                    },
                singleLine = true,
                textStyle = style,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { if (saisie.isNotBlank()) ajouter(saisie) }),
                cursorBrush = SolidColor(cf.texte),
                decorationBox = { interieur ->
                    Box {
                        if (saisie.isEmpty()) Text(if (fixes.isEmpty() && liste.isEmpty()) indice else "Ajouter", style = style.copy(color = cf.placeholder))
                        interieur()
                    }
                },
            )
        }
        Propositions(suggestions, client, ajouter)
    }
}

@Composable
private fun Etiquette(nom: String, nouvelle: Boolean, retirer: (() -> Unit)?) {
    val cf = couleursFil()
    val forme = RoundedCornerShape(16.dp)
    Row(
        Modifier.height(32.dp).clip(forme).background(cf.puceActive)
            .then(if (nouvelle) Modifier.border(1.5.dp, Orange, forme) else Modifier)
            .padding(start = 12.dp, end = if (retirer == null) 12.dp else 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(nom, Modifier.widthIn(max = 240.dp), color = cf.texte, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (retirer != null) {
            Box(
                Modifier.size(28.dp).clip(RoundedCornerShape(14.dp)).clickable(onClick = retirer)
                    .semantics { contentDescription = "Retirer $nom" },
                contentAlignment = Alignment.Center,
            ) { Text("×", color = cf.gris, fontSize = 17.sp) }
        }
    }
}

/** Propositions sous le champ : équipements du client, puis l'étiquette nouvelle. */
@Composable
private fun Propositions(s: SuggestionsEquipements, client: String, choisir: (String) -> Unit) {
    if (s.connus.isEmpty() && s.nouveau == null) return
    val cf = couleursFil()
    Column(Modifier.padding(top = 4.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(cf.champ)) {
        if (s.connus.isNotEmpty()) {
            Text("Chez ${client.trim()}", Modifier.padding(start = 14.dp, end = 14.dp, top = 8.dp, bottom = 2.dp), color = cf.gris, fontSize = 12.sp)
        }
        s.connus.forEach { c ->
            HorizontalDivider(color = cf.trait)
            Ligne(c.nom, if (c.chantiers > 1u) "${c.chantiers} chantiers" else "1 chantier", gras = false) { choisir(c.nom) }
        }
        s.nouveau?.let { n ->
            if (s.connus.isNotEmpty()) HorizontalDivider(color = cf.trait)
            Ligne("+ $n", "nouveau", gras = true) { choisir(n) }
        }
    }
}

@Composable
private fun Ligne(texte: String, note: String, gras: Boolean, clic: () -> Unit) {
    val cf = couleursFil()
    Row(
        Modifier.fillMaxWidth().clickable(onClick = clic).defaultMinSize(minHeight = 44.dp).padding(horizontal = 14.dp, vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            texte, Modifier.weight(1f), color = if (gras) MaterialTheme.colorScheme.primary else cf.texte, fontSize = 15.sp,
            fontWeight = if (gras) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        Text(note, Modifier.padding(start = 8.dp), color = cf.gris, fontSize = 14.sp, fontWeight = if (gras) FontWeight.SemiBold else FontWeight.Normal)
    }
}
