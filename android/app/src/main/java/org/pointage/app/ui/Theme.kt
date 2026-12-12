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

// Palette des maquettes, à respecter exactement ; couleursFil() donne les variantes sombre et claire.
// Couleurs des maquettes : barre cobalt, orange haute visibilité pour le pointage.
val Cobalt = Color(0xFF1A47C9)
val Orange = Color(0xFFFF6A13)
val FondOrange = Color(0xFFFFF1E8)

/** Palette exacte de la maquette validée, forcée (pas de couleurs dynamiques). */
class CouleursFil(
    val fond: Color, val mesBulles: Color, val autresBulles: Color, val texte: Color, val gris: Color,
    val saisie: Color, val champ: Color,
    val trait: Color, val avatar: Color, val initiale: Color, val barreBasse: Color,
    val placeholder: Color, val contourFocus: Color, val puceActive: Color,
    val creerOff: Color, val creerOffTexte: Color,
    val bande: Color, val feuille: Color, val voile: Color,
    val avatarNeutre: Color, val initialeNeutre: Color, val interrupteurOff: Color, val pointVert: Color,
) {
    companion object {
        val Sombre = CouleursFil(
            Color(0xFF151A22), Color(0xFF26324A), Color(0xFF20252E), Color(0xFFE8EBF1), Color(0xFF9AA3B2),
            Color(0xFF11151C), Color(0xFF1E2430),
            Color(0xFF20252E), Color(0xFF26324A), Color(0xFFC9D4F5), Color(0xFF11151C),
            Color(0xFF6B7484), Color(0xFF3A4A6E), Color(0xFF26324A), Color(0xFF3A2A20), Color(0xFF9A7A66),
            Color(0xFF1B2029), Color(0xFF1B2029), Color(0x80000000),
            Color(0xFF20252E), Color(0xFF9AA3B2), Color(0xFF3A4250), Color(0xFF5AA469),
        )
        val Claire = CouleursFil(
            Color(0xFFF4F5F7), Color(0xFFDFE6F7), Color(0xFFFFFFFF), Color(0xFF141821), Color(0xFF5D6675),
            Color(0xFFFFFFFF), Color(0xFFECEEF2),
            Color(0xFFE3E6EA), Color(0xFFDFE6F7), Color(0xFF1A47C9), Color(0xFFFFFFFF),
            Color(0xFF8A93A3), Color(0xFFB5C3E8), Color(0xFFDFE6F7), Color(0xFFF2DFD2), Color(0xFFB59A88),
            Color(0xFFFFFFFF), Color(0xFFFFFFFF), Color(0x80000000),
            Color(0xFFECEEF2), Color(0xFF5D6675), Color(0xFFC9CED6), Color(0xFF3E8E52),
        )
    }
}

val SousTitreBarre = Color(0xFFC9D4F5)

@Composable
fun couleursFil(): CouleursFil = if (isSystemInDarkTheme()) CouleursFil.Sombre else CouleursFil.Claire

@Composable
fun Theme(contenu: @Composable () -> Unit) {
    val cf = couleursFil()
    val couleurs = if (isSystemInDarkTheme()) {
        darkColorScheme(
            primary = Color(0xFF8FB0FF), secondary = Orange,
            background = cf.fond, surface = cf.fond, onBackground = cf.texte, onSurface = cf.texte,
            onSurfaceVariant = cf.gris, outlineVariant = cf.trait,
        )
    } else {
        lightColorScheme(
            primary = Cobalt, secondary = Orange,
            background = cf.fond, surface = cf.fond, onBackground = cf.texte, onSurface = cf.texte,
            onSurfaceVariant = cf.gris, outlineVariant = cf.trait,
        )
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
fun jourCourt(d: java.time.LocalDate): String = fJour.format(d)
fun jourLong(d: java.time.LocalDate): String = fJourLong.format(d)
fun hm(min: Long): String = "${min / 60}h${(min % 60).toString().padStart(2, '0')}"

val LIEUX = linkedMapOf("atelier" to "Dépôt", "domicile" to "Domicile", "autre" to "Autre chantier")

private val fHeureEspacee = DateTimeFormatter.ofPattern("H 'h' mm", fr)

/** « 7 h 30 » : heure de la maquette du fil. */
fun heureEspacee(ms: Long): String = fHeureEspacee.format(Instant.ofEpochMilli(ms).atZone(zone))

/** « 6 h 15 » : durée sur site du fil. */
fun hmEspace(min: Long): String = "${min / 60} h ${(min % 60).toString().padStart(2, '0')}"

private val fHeureCourte = DateTimeFormatter.ofPattern("H:mm", fr)
private val fSemaine = DateTimeFormatter.ofPattern("EEE", fr)

/** Heure de la liste des chantiers : « 9:12 » aujourd'hui, « hier », sinon le jour abrégé (« lun. »). */
fun heureListe(ms: Long): String {
    val t = Instant.ofEpochMilli(ms).atZone(zone)
    val aujourdhui = java.time.LocalDate.now(zone)
    return when (t.toLocalDate()) {
        aujourdhui -> fHeureCourte.format(t)
        aujourdhui.minusDays(1) -> "hier"
        else -> fSemaine.format(t)
    }
}

private val fJourMois = DateTimeFormatter.ofPattern("EEE dd", fr)

/** Dernière activité d'un membre : « actif à 9:12 », « actif hier », « actif le lun. 07 ». */
fun activite(ms: Long): String {
    val t = Instant.ofEpochMilli(ms).atZone(zone)
    val aujourdhui = java.time.LocalDate.now(zone)
    return when (t.toLocalDate()) {
        aujourdhui -> "actif à ${fHeureCourte.format(t)}"
        aujourdhui.minusDays(1) -> "actif hier"
        else -> "actif le ${fJourMois.format(t)}"
    }
}

/** « il y a 2 min », « il y a 3 h », « il y a 2 j » ; 0 : « jamais ». */
fun ilYa(ms: Long, maintenant: Long = System.currentTimeMillis()): String {
    if (ms <= 0) return "jamais"
    val min = ((maintenant - ms) / 60_000).coerceAtLeast(0)
    return when {
        min < 1 -> "à l'instant"
        min < 60 -> "il y a $min min"
        min < 1440 -> "il y a ${min / 60} h"
        else -> "il y a ${min / 1440} j"
    }
}

/** « expire dans 2 j » ou, sous 24 h, « expire dans 5 h ». */
fun expireDans(ms: Long, maintenant: Long = System.currentTimeMillis()): String {
    val h = ((ms - maintenant + 3_599_999) / 3_600_000).coerceAtLeast(1)
    return if (h >= 24) "expire dans ${h / 24} j" else "expire dans $h h"
}
