package org.pointage.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import java.io.ByteArrayOutputStream
import java.io.File

private const val COTE_MAX = 1600
private const val TAILLE_MAX = 5 * 1024 * 1024

/** Photo choisie → JPEG réduit (côté le plus long 1600 px, qualité 80, 5 Mo au plus), orientation appliquée. */
fun reduirePhoto(contexte: Context, uri: Uri): ByteArray {
    val ouvrir = { contexte.contentResolver.openInputStream(uri) ?: error("Photo illisible") }
    val bornes = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    ouvrir().use { BitmapFactory.decodeStream(it, null, bornes) }
    val plusLong = maxOf(bornes.outWidth, bornes.outHeight)
    if (plusLong <= 0) error("Photo illisible")
    val options = BitmapFactory.Options().apply { inSampleSize = echantillon(plusLong, COTE_MAX) }
    val brut = ouvrir().use { BitmapFactory.decodeStream(it, null, options) } ?: error("Photo illisible")
    val angle = ouvrir().use { orientation(ExifInterface(it)) }
    val echelle = minOf(1f, COTE_MAX.toFloat() / maxOf(brut.width, brut.height))
    val m = Matrix().apply { postScale(echelle, echelle); postRotate(angle) }
    val image = Bitmap.createBitmap(brut, 0, 0, brut.width, brut.height, m, true)
    var qualite = 80
    while (true) {
        val sortie = ByteArrayOutputStream()
        image.compress(Bitmap.CompressFormat.JPEG, qualite, sortie)
        if (sortie.size() <= TAILLE_MAX || qualite <= 30) return sortie.toByteArray()
        qualite -= 10
    }
}

private fun orientation(exif: ExifInterface) = when (exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, 1)) {
    ExifInterface.ORIENTATION_ROTATE_90 -> 90f
    ExifInterface.ORIENTATION_ROTATE_180 -> 180f
    ExifInterface.ORIENTATION_ROTATE_270 -> 270f
    else -> 0f
}

/** Plus grande puissance de 2 qui garde le côté le plus long au moins égal à `cible`. */
private fun echantillon(plusLong: Int, cible: Int): Int {
    var n = 1
    while (plusLong / (n * 2) >= cible) n *= 2
    return n
}

/** Ranger le fichier sous son SHA-256 ; renvoie le hash. */
fun rangerPhoto(contexte: Context, octets: ByteArray): String {
    val hash = sha256(octets)
    val dossier = dossierFichiers(contexte).apply { mkdirs() }
    val f = File(dossier, hash)
    if (!f.exists()) {
        val tmp = File(dossier, "$hash.tmp")
        tmp.writeBytes(octets)
        tmp.renameTo(f)
    }
    return hash
}

/** Vignette d'une photo rangée, décodée à la taille demandée (inSampleSize) ; null si absente. */
fun lirePhoto(contexte: Context, hash: String, cote: Int): Bitmap? {
    if (!Regex("[0-9a-f]{64}").matches(hash)) return null
    val f = File(dossierFichiers(contexte), hash)
    if (!f.exists()) return null
    val bornes = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(f.path, bornes)
    val options = BitmapFactory.Options().apply { inSampleSize = echantillon(maxOf(bornes.outWidth, bornes.outHeight), cote) }
    return BitmapFactory.decodeFile(f.path, options)
}
