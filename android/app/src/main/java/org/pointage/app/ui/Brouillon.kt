package org.pointage.app.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// Pointage brouillon (ADR 0018) : un pointillé orange le distingue partout, comme dans la maquette.

/** Fond orangé des encadrés « à rattacher », en clair et en sombre. */
@Composable
fun fondBrouillon(): Color = if (isSystemInDarkTheme()) Color(0xFF2C1A0E) else FondOrange

/** Orange lisible en texte : « À rattacher ». */
@Composable
fun texteBrouillon(): Color = if (isSystemInDarkTheme()) Color(0xFFFF9A5C) else Color(0xFFC2410C)

private val tirets = PathEffect.dashPathEffect(floatArrayOf(12f, 8f))

/** Contour en pointillé, coins arrondis. */
fun Modifier.pointille(couleur: Color, coins: Dp): Modifier = drawBehind {
    val e = 1.5.dp.toPx()
    drawRoundRect(
        couleur, topLeft = Offset(e / 2, e / 2), size = size.copy(size.width - e, size.height - e),
        cornerRadius = CornerRadius(coins.toPx()), style = Stroke(e, pathEffect = tirets),
    )
}

/** Trait vertical en pointillé, à la place du trait plein d'une journée. */
fun Modifier.traitPointille(couleur: Color): Modifier = drawBehind {
    val e = size.width
    drawLine(couleur, Offset(e / 2, 0f), Offset(e / 2, size.height), e, pathEffect = PathEffect.dashPathEffect(floatArrayOf(18f, 12f)))
}
