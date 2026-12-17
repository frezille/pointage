package org.pointage.app.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlin.math.abs

private const val ZOOM_MAX = 5f
private const val ZOOM_DOUBLE = 2.5f

/**
 * Photo en plein écran, sur fond noir (maquette validée le 17 déc.) : pincer ou
 * toucher deux fois pour zoomer (×5 au plus), glisser pour se déplacer ; sans zoom,
 * glisser vers le bas ferme. Un toucher masque ou affiche l'auteur et la légende.
 */
@Composable
fun Visionneuse(photo: Bitmap, titre: String, sousTitre: String, legende: String, fermer: () -> Unit) {
    var echelle by remember { mutableFloatStateOf(1f) }
    var decalage by remember { mutableStateOf(Offset.Zero) }
    var glisse by remember { mutableFloatStateOf(0f) }
    var infos by remember { mutableStateOf(true) }
    var taille by remember { mutableStateOf(IntSize.Zero) }
    val seuil = with(androidx.compose.ui.platform.LocalDensity.current) { 120.dp.toPx() }

    // La photo agrandie ne sort jamais de l'écran : on ne voit pas de bord noir en se déplaçant.
    fun borner(o: Offset, s: Float): Offset {
        val mx = taille.width * (s - 1) / 2
        val my = taille.height * (s - 1) / 2
        return Offset(o.x.coerceIn(-mx, mx), o.y.coerceIn(-my, my))
    }

    Dialog(fermer, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val fond = 1f - (abs(glisse) / (seuil * 3)).coerceAtMost(0.6f)
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = fond)).onSizeChanged { taille = it }) {
            Image(
                photo.asImageBitmap(), "Photo",
                Modifier.fillMaxSize()
                    .pointerInput(Unit) {
                        detectTapGestures(
                            onTap = { infos = !infos },
                            onDoubleTap = { p ->
                                if (echelle > 1f) { echelle = 1f; decalage = Offset.Zero }
                                else {
                                    echelle = ZOOM_DOUBLE
                                    val centre = Offset(size.width / 2f, size.height / 2f)
                                    decalage = borner((centre - p) * (ZOOM_DOUBLE - 1), ZOOM_DOUBLE)
                                }
                            },
                        )
                    }
                    .pointerInput(Unit) {
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false)
                            do {
                                val ev = awaitPointerEvent()
                                val zoom = ev.calculateZoom()
                                val pan = ev.calculatePan()
                                if (zoom != 1f || echelle > 1f) {
                                    echelle = (echelle * zoom).coerceIn(1f, ZOOM_MAX)
                                    decalage = if (echelle == 1f) Offset.Zero else borner(decalage + pan, echelle)
                                } else glisse += pan.y
                                if (zoom != 1f || pan != Offset.Zero) ev.changes.forEach { if (it.positionChanged()) it.consume() }
                            } while (ev.changes.any { it.pressed })
                            if (echelle == 1f && abs(glisse) > seuil) fermer() else glisse = 0f
                        }
                    }
                    .graphicsLayer {
                        scaleX = echelle; scaleY = echelle
                        translationX = decalage.x; translationY = decalage.y + glisse
                    },
                contentScale = ContentScale.Fit,
            )
            if (infos) {
                Row(
                    Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.6f), Color.Transparent)))
                        .statusBarsPadding().padding(start = 4.dp, end = 16.dp, top = 4.dp, bottom = 24.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(fermer) { Icon(Pictos.retour, "Fermer", tint = Color.White) }
                    Column {
                        Text(titre, color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                        Text(sousTitre, color = Color.White.copy(alpha = 0.8f), fontSize = 13.sp)
                    }
                }
                if (legende.isNotBlank()) Text(
                    legende,
                    Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                        .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.7f))))
                        .navigationBarsPadding().padding(start = 16.dp, end = 16.dp, top = 28.dp, bottom = 20.dp),
                    color = Color.White, fontSize = 15.sp,
                )
            }
        }
    }
}
