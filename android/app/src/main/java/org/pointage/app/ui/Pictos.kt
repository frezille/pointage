package org.pointage.app.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp

/** Pictogrammes des maquettes, dessinés à la main : pas de bibliothèque d'icônes. */
object Pictos {
    private fun trait(chemin: String) = ImageVector.Builder(
        defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f,
    ).addPath(
        pathData = PathParser().parsePathString(chemin).toNodes(),
        stroke = SolidColor(Color.Black), strokeLineWidth = 2.2f,
        strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round,
    ).build()

    val trajet = trait("M3 16V12l2-5h14l2 5v4M3 16h18M7 16v2M17 16v2M6.5 12h.01M17.5 12h.01")
    val pause = trait("M12 3.5a8.5 8.5 0 1 0 0.01 0M10 9v6M14 9v6")
    val depot = trait("M3 20V9l9-5 9 5v11zM9 20v-6h6v6")
    val domicile = trait("M4 11l8-7 8 7M6 10v10h12V10")
    val retour = trait("M15 5l-7 7 7 7")
    val plus = trait("M12 5v14M5 12h14")
    val horloge = trait("M12 3.5a8.5 8.5 0 1 0 0.01 0M12 7.5V12l3 2")
    val chat = trait("M4 5h16v11H9l-5 4z")
    val clients = trait("M4 20V9l5 3V9l5 3V5h6v15zM8 16h1M13 16h1M17 16h1")
    val machine = trait("M12 9a3 3 0 1 0 0.01 0M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1")
    val formulaire = trait("M6 3h9l4 4v14H6zM14 3v5h5M9 12h7M9 16h7")
    val semaine = trait("M4 5h16v15H4zM4 10h16M9 3v4M15 3v4")
    val envoyer = trait("M4 12l16-8-6 16-3-7z")
    val equipe = trait("M9 11a3.5 3.5 0 1 0 0.01 0M2.5 20c0-3.5 3-5.5 6.5-5.5s6.5 2 6.5 5.5M17 8a3 3 0 0 1 0 6M18.5 15c2 .6 3 2.3 3 5")
    val photo = trait("M4 7h4l2-3h4l2 3h4v13H4zM12 10a3.5 3.5 0 1 0 0.01 0")
    val coche = trait("M5 12.5l4.5 4.5L19 7.5")
    val engrenage = trait("M12 9a3 3 0 1 0 0.01 0M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z")
    val partage = trait("M12 3v12M7 8l5-5 5 5M5 13v6a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-6")
    val synchro = trait("M20 12a8 8 0 1 1-2.3-5.7M20 4v5h-5")
    val info = trait("M12 3a9 9 0 1 0 0.01 0M12 11v6M12 7.5v.5")
}
