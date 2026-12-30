package org.pointage.app.ui

import android.content.Context
import android.content.Intent
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.pdf.PdfDocument
import androidx.core.content.FileProvider
import uniffi.pointage_ffi.Journee
import uniffi.pointage_ffi.Totaux
import java.io.File
import java.text.Normalizer
import java.time.LocalDate
import java.time.Month
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.time.temporal.IsoFields
import java.util.Locale

/** Période exportée : [debut, fin) en jours locaux ; `texte` va dans le sous-titre du PDF. */
class Periode(val libelle: String, val texte: String, val debut: LocalDate, val fin: LocalDate) {
    fun contient(j: Journee): Boolean = LocalDate.parse(j.jour).let { it >= debut && it < fin }
}

private val fJour = DateTimeFormatter.ofPattern("EEE dd", Locale.FRANCE)
private val fCourte = DateTimeFormatter.ofPattern("d MMM yyyy", Locale.FRANCE)
private val fJourMois = DateTimeFormatter.ofPattern("d MMM", Locale.FRANCE)

private fun nomMois(m: Month): String =
    m.getDisplayName(TextStyle.FULL, Locale.FRANCE).replaceFirstChar { it.uppercase() }

/** Semaine affichée, mois en cours, mois précédent. */
fun periodes(lundi: LocalDate, aujourdhui: LocalDate): List<Periode> {
    val semaine = Periode(
        "Semaine affichée",
        "semaine ${lundi.get(IsoFields.WEEK_OF_WEEK_BASED_YEAR)}, du ${fJourMois.format(lundi)} au ${fCourte.format(lundi.plusDays(6))}",
        lundi, lundi.plusDays(7),
    )
    val mois = { d: LocalDate ->
        val debut = d.withDayOfMonth(1)
        Periode(nomMois(d.month), "${nomMois(d.month).lowercase()} ${d.year}", debut, debut.plusMonths(1))
    }
    return listOf(semaine, mois(aujourdhui), mois(aujourdhui.minusMonths(1)))
}

/** Une cellule de tableur ne doit jamais être lue comme une formule (comme `cellule()` de la console). */
fun cellule(v: Any?): String {
    var s = v?.toString().orEmpty()
    if (s.isNotEmpty() && s[0] in "=+-@\t\r") s = "'$s"
    return if (s.any { it in "\";\n\r" }) "\"" + s.replace("\"", "\"\"") + "\"" else s
}

private fun lieu(l: String) = when (l) {
    "atelier" -> "Dépôt"
    "domicile" -> "Domicile"
    "autre" -> "Autre chantier"
    else -> l
}

private val ENTETE_CSV = listOf(
    "Jour", "Membre", "Chantier", "Départ", "Retour", "Pause (min)", "Total (min)", "Sur site (min)",
    "Trajet aller (min)", "Trajet retour (min)", "Lieu de départ", "Lieu de retour", "Corrigé", "Motifs",
)

/** Même colonnes et même format que `csv()` de la console, séparateur « ; », fin de ligne CRLF. */
fun csv(journees: List<Journee>, membre: String, chantier: (String) -> String): String {
    val lignes = journees.map { j ->
        listOf(
            j.jour, membre, chantier(j.canal), heureEspacee(j.depart), heureEspacee(j.retour), j.pauseMin, j.totalMin, j.surSiteMin,
            j.trajetAllerMin, j.trajetRetourMin, lieu(j.lieuDepart), lieu(j.lieuRetour), if (j.corrige) "oui" else "non", j.motifs.joinToString(" | "),
        )
    }
    return (listOf(ENTETE_CSV) + lignes).joinToString("\r\n", postfix = "\r\n") { l -> l.joinToString(";") { cellule(it) } }
}

private fun hmPdf(min: Long) = "${min / 60}:${(min % 60).toString().padStart(2, '0')}"

private fun horaire(ms: Long) = heureEspacee(ms).replace(" h ", ":").trimStart('0').ifEmpty { "0" }

/** Page A4 en points (595 × 842), tableau Jour / Chantier / Horaires / Pause / Total / dont sur site / dont trajets. */
private class PageFeuille(val doc: PdfDocument) {
    val gauche = 40f
    val droite = 555f
    val bas = 800f
    val noir = Paint().apply { color = 0xFF111111.toInt(); textSize = 10f; isAntiAlias = true }
    val gras = Paint(noir).apply { typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD) }
    val gris = Paint(noir).apply { color = 0xFF555555.toInt(); textSize = 9f }
    val trait = Paint().apply { color = 0xFFDDDDDD.toInt(); strokeWidth = 0.5f }
    private var page: PdfDocument.Page? = null
    private var numero = 0
    lateinit var c: android.graphics.Canvas
    var y = 0f

    fun nouvellePage() {
        page?.let { doc.finishPage(it) }
        numero++
        page = doc.startPage(PdfDocument.PageInfo.Builder(595, 842, numero).create()).also { c = it.canvas }
        y = 50f
    }

    fun fin() { page?.let { doc.finishPage(it) } }

    fun droit(texte: String, x: Float, p: Paint) = c.drawText(texte, x - p.measureText(texte), y, p)

    fun ligne(p: Paint = trait) { c.drawLine(gauche, y, droite, y, p) }

    /** Coupe un texte en lignes de largeur donnée (sans dépendance). */
    fun coupe(texte: String, p: Paint, largeur: Float): List<String> {
        val out = mutableListOf<String>()
        var cur = ""
        for (mot in texte.split(' ')) {
            val essai = if (cur.isEmpty()) mot else "$cur $mot"
            if (p.measureText(essai) > largeur && cur.isNotEmpty()) { out += cur; cur = mot } else cur = essai
        }
        return out + cur
    }

    fun tronque(texte: String, p: Paint, largeur: Float): String {
        if (p.measureText(texte) <= largeur) return texte
        val n = p.breakText(texte, true, largeur - p.measureText("…"), null)
        return texte.take(n) + "…"
    }
}

private const val X_CHANTIER = 92f
private const val X_HORAIRES = 245f
private const val X_PAUSE = 340f
private const val X_TOTAL = 400f
private const val X_SURSITE = 480f
private const val X_TRAJETS = 555f

private fun enteteTableau(f: PageFeuille) {
    f.y += 14f
    f.c.drawText("Jour", f.gauche, f.y, f.gras); f.c.drawText("Chantier", X_CHANTIER, f.y, f.gras)
    f.c.drawText("Horaires", X_HORAIRES, f.y, f.gras)
    f.droit("Pause", X_PAUSE, f.gras); f.droit("Total", X_TOTAL, f.gras)
    f.droit("dont sur site", X_SURSITE, f.gras); f.droit("dont trajets", X_TRAJETS, f.gras)
    f.y += 4f
    f.ligne(f.noir)
}

private fun ligneJournee(f: PageFeuille, j: Journee, chantier: String) {
    f.y += 14f
    f.c.drawText(fJour.format(LocalDate.parse(j.jour)), f.gauche, f.y, f.noir)
    f.c.drawText(f.tronque(chantier + if (j.corrige) " *" else "", f.noir, X_HORAIRES - X_CHANTIER - 8f), X_CHANTIER, f.y, f.noir)
    f.c.drawText("${horaire(j.depart)}–${horaire(j.retour)}", X_HORAIRES, f.y, f.noir)
    f.droit(if (j.pauseMin > 0) hmPdf(j.pauseMin) else "–", X_PAUSE, f.noir)
    f.droit(hmPdf(j.totalMin), X_TOTAL, f.gras)
    f.droit(hmPdf(j.surSiteMin), X_SURSITE, f.noir)
    f.droit(hmPdf(j.trajetAllerMin + j.trajetRetourMin), X_TRAJETS, f.noir)
    f.y += 4f
    f.ligne()
}

private fun totalEtPied(f: PageFeuille, js: List<Journee>, t: Totaux, depuisLe: String) {
    val jours = js.map { it.jour }.distinct().size
    f.y += 4f
    f.ligne(f.noir)
    f.y += 14f
    f.c.drawText("Total · $jours jour${if (jours > 1) "s" else ""}", f.gauche, f.y, f.gras)
    f.droit(hmPdf(js.sumOf { it.pauseMin }), X_PAUSE, f.gras)
    f.droit(hmPdf(js.sumOf { it.totalMin }), X_TOTAL, f.gras)
    f.droit(hmPdf(js.sumOf { it.surSiteMin }), X_SURSITE, f.gras)
    f.droit(hmPdf(js.sumOf { it.trajetAllerMin + it.trajetRetourMin }), X_TRAJETS, f.gras)
    val texte = "La pause est déjà retirée du total. Trajets : dépôt ${hmPdf(t.trajetAtelier)} · domicile ${hmPdf(t.trajetDomicile)}" +
        (if (t.trajetAutre > 0) " · autres ${hmPdf(t.trajetAutre)}" else "") +
        (if (js.any { it.corrige }) ". * journée corrigée" else "") +
        ". Établi le $depuisLe depuis le journal signé de Pointage ; la qualification (heures sup., trajets payés) reste à faire par l'employeur."
    f.y += 10f
    f.coupe(texte, f.gris, f.droite - f.gauche).forEach { f.y += 12f; f.c.drawText(it, f.gauche, f.y, f.gris) }
}

/** Feuille d'heures PDF (PdfDocument d'Android) : une ligne par journée, pagination, total et pied. */
fun pdf(
    prenom: String, entreprise: String, periode: Periode, js: List<Journee>, t: Totaux,
    chantier: (String) -> String, aujourdhui: LocalDate, sortie: File,
) {
    val doc = PdfDocument()
    val f = PageFeuille(doc)
    f.nouvellePage()
    f.c.drawText("Feuille d'heures · $prenom", f.gauche, f.y, Paint(f.gras).apply { textSize = 15f })
    f.y += 16f
    val sous = listOf(entreprise, periode.texte).filter { it.isNotBlank() }.joinToString(" · ")
    f.c.drawText(sous, f.gauche, f.y, Paint(f.gris).apply { textSize = 11f })
    f.y += 14f
    f.c.drawText("Total = retour − départ − pause = sur site + trajets", f.gauche, f.y, f.gras)
    enteteTableau(f)
    for (j in js) {
        if (f.y + 20f > f.bas) { f.nouvellePage(); f.y -= 14f; enteteTableau(f) }
        ligneJournee(f, j, chantier(j.canal))
    }
    if (f.y + 90f > f.bas) { f.nouvellePage(); f.y -= 14f }
    totalEtPied(f, js, t, fCourte.format(aujourdhui))
    f.fin()
    sortie.outputStream().use { doc.writeTo(it) }
    doc.close()
}

/** Nom de fichier sûr : lettres sans accent, chiffres, tirets. */
fun nomSur(s: String): String =
    Normalizer.normalize(s, Normalizer.Form.NFD).replace(Regex("[^A-Za-z0-9]+"), "-").trim('-').ifEmpty { "membre" }

/** Fichier d'export dans cacheDir/exports/ (les anciens exports sont supprimés). */
fun fichierExport(contexte: Context, prenom: String, p: Periode, extension: String): File {
    val dossier = File(contexte.cacheDir, "exports").apply { mkdirs() }
    dossier.listFiles()?.forEach { it.delete() }
    return File(dossier, "heures-${nomSur(prenom)}-${p.debut}_${p.fin.minusDays(1)}.$extension")
}

fun ecrireCsv(fichier: File, contenu: String) {
    // BOM UTF-8 : Excel reconnaît ainsi les accents.
    fichier.writeBytes(byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()) + contenu.toByteArray(Charsets.UTF_8))
}

/** PageFeuille de partage Android ; rien ne part sans ce geste. */
fun partager(contexte: Context, fichier: File, type: String) {
    val uri = FileProvider.getUriForFile(contexte, "${contexte.packageName}.exports", fichier)
    val envoi = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    contexte.startActivity(Intent.createChooser(envoi, "Partager"))
}

/** Ouvre le fichier directement dans l'appli installée (lecteur PDF, tableur). Faux si aucune ne sait le lire. */
fun ouvrir(contexte: Context, fichier: File, type: String): Boolean {
    val uri = FileProvider.getUriForFile(contexte, "${contexte.packageName}.exports", fichier)
    val vue = Intent(Intent.ACTION_VIEW).setDataAndType(uri, type)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    return try { contexte.startActivity(vue); true } catch (_: android.content.ActivityNotFoundException) { false }
}
