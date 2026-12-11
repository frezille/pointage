package org.pointage.app.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

// Couleurs des maquettes : barre cobalt, orange haute visibilité pour le pointage.
val Cobalt = Color(0xFF1A47C9)
val Orange = Color(0xFFFF6A13)
val FondOrange = Color(0xFFFFF1E8)

/** Palette exacte de la maquette validée, forcée (pas de couleurs dynamiques). */
class CouleursFil(
    val fond: Color, val mesBulles: Color, val autresBulles: Color, val texte: Color, val gris: Color,
    val saisie: Color, val champ: Color,
) {
    companion object {
        val Sombre = CouleursFil(
            Color(0xFF151A22), Color(0xFF26324A), Color(0xFF20252E), Color(0xFFE8EBF1), Color(0xFF9AA3B2),
            Color(0xFF11151C), Color(0xFF1E2430),
        )
        val Claire = CouleursFil(
            Color(0xFFF4F5F7), Color(0xFFDFE6F7), Color(0xFFFFFFFF), Color(0xFF141821), Color(0xFF5D6675),
            Color(0xFFFFFFFF), Color(0xFFECEEF2),
        )
    }
}

val SousTitreBarre = Color(0xFFC9D4F5)

@Composable
fun couleursFil(): CouleursFil = if (isSystemInDarkTheme()) CouleursFil.Sombre else CouleursFil.Claire

@Composable
fun Theme(contenu: @Composable () -> Unit) {
    val couleurs = if (isSystemInDarkTheme()) {
        darkColorScheme(primary = Color(0xFF8FB0FF), secondary = Orange)
    } else {
        lightColorScheme(primary = Cobalt, secondary = Orange)
    }
    MaterialTheme(colorScheme = couleurs, content = contenu)
}

val zone: ZoneId get() = ZoneId.systemDefault()
private val fr = Locale.FRANCE
private val fHeure = DateTimeFormatter.ofPattern("HH'h'mm", fr)
private val fJour = DateTimeFormatter.ofPattern("EEE d MMM", fr)
private val fJourLong = DateTimeFormatter.ofPattern("EEEE d MMMM", fr)

fun heure(ms: Long): String = fHeure.format(Instant.ofEpochMilli(ms).atZone(zone))
fun jourCourt(ms: Long): String = fJour.format(Instant.ofEpochMilli(ms).atZone(zone))
fun jourLong(d: java.time.LocalDate): String = fJourLong.format(d)
fun hm(min: Long): String = "${min / 60}h${(min % 60).toString().padStart(2, '0')}"

val LIEUX = linkedMapOf("atelier" to "Dépôt", "domicile" to "Domicile", "autre" to "Autre chantier")

private val fHeureEspacee = DateTimeFormatter.ofPattern("H 'h' mm", fr)

/** « 7 h 30 » : heure de la maquette du fil. */
fun heureEspacee(ms: Long): String = fHeureEspacee.format(Instant.ofEpochMilli(ms).atZone(zone))

/** « 6 h 15 » : durée sur site du fil. */
fun hmEspace(min: Long): String = "${min / 60} h ${(min % 60).toString().padStart(2, '0')}"
