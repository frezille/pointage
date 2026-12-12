package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Le champ de saisie unique de l'appli : rempli, sans contour, contour discret au focus.
 * L'indice et le texte tapé partagent exactement le même style (taille et hauteur de
 * ligne) : le champ garde la même hauteur quand on commence à taper.
 */
@Composable
fun Champ(
    valeur: String,
    change: (String) -> Unit,
    modifier: Modifier = Modifier,
    libelle: String? = null,
    indice: String? = null,
    aide: String? = null,
    uneLigne: Boolean = true,
    lignesMax: Int = 4,
    coins: Dp = 14.dp,
    actionClavier: (() -> Unit)? = null,
) {
    val cf = couleursFil()
    var focus by remember { mutableStateOf(false) }
    val forme = RoundedCornerShape(coins)
    val style = TextStyle(color = cf.texte, fontSize = 16.sp, lineHeight = 22.sp)
    Column(modifier) {
        libelle?.let { Text(it, Modifier.padding(start = 4.dp, bottom = 6.dp), color = cf.gris, fontSize = 13.sp) }
        BasicTextField(
            valeur, change,
            Modifier.fillMaxWidth().onFocusChanged { focus = it.isFocused }
                .clip(forme).background(cf.champ)
                .then(if (focus) Modifier.border(2.dp, cf.contourFocus, forme) else Modifier),
            singleLine = uneLigne,
            maxLines = if (uneLigne) 1 else lignesMax,
            textStyle = style,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { actionClavier?.invoke() }),
            cursorBrush = SolidColor(cf.texte),
            decorationBox = { interieur ->
                Box(Modifier.padding(horizontal = 14.dp, vertical = 13.dp)) {
                    if (valeur.isEmpty() && indice != null) Text(indice, style = style.copy(color = cf.placeholder))
                    interieur()
                }
            },
        )
        aide?.let { Text(it, Modifier.padding(start = 4.dp, top = 4.dp), color = cf.gris, fontSize = 12.sp) }
    }
}
