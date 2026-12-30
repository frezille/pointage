@file:OptIn(ExperimentalMaterial3Api::class)

package org.pointage.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.input.pointer.pointerInput
import kotlinx.coroutines.launch
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.pointage.app.Etat
import org.pointage.app.Vue
import uniffi.pointage_ffi.Journee
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.temporal.IsoFields
import java.time.temporal.TemporalAdjusters
import java.util.Locale

private val tnum = TextStyle(fontFeatureSettings = "tnum")
private val fJourListe = DateTimeFormatter.ofPattern("EEE dd", Locale.FRANCE)
private val fJourTitre = DateTimeFormatter.ofPattern("EEE d", Locale.FRANCE)
private val fJourMois = DateTimeFormatter.ofPattern("d MMM", Locale.FRANCE)
private val fJourLong = DateTimeFormatter.ofPattern("EEEE d MMMM", Locale.FRANCE)
private val Rouge = Color(0xFFC62828)

/** Une icône suivie d'une durée : le détail des heures sans mots. `description` est lue par le lecteur d'écran. */
@Composable
private fun Puce(cf: CouleursFil, icone: androidx.compose.ui.graphics.vector.ImageVector, description: String, minutes: Long) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Icon(icone, null, Modifier.size(16.dp), tint = cf.gris)
        Text(hmEspace(minutes), Modifier.semantics { contentDescription = "$description ${hmEspace(minutes)}" },
            color = cf.gris, fontSize = 13.sp, style = tnum, maxLines = 1)
    }
}

/** « 7 – 13 déc. » ou « 29 déc. – 4 janv. » quand la semaine chevauche deux mois. */
private fun plage(lundi: LocalDate): String {
    val fin = lundi.plusDays(6)
    return if (lundi.month == fin.month) "${lundi.dayOfMonth} – ${fJourMois.format(fin)}"
    else "${fJourMois.format(lundi)} – ${fJourMois.format(fin)}"
}

/** Mes heures de la semaine, d'après mes journées (corrections appliquées). */
@Composable
fun Semaine(etat: Etat) {
    val cf = couleursFil()
    // La semaine regardée et la position de la liste vivent dans Etat : on les retrouve au retour d'un pointage lié.
    val lundi = etat.lundiSemaine ?: LocalDate.now().with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY)).toString()
    val defilement = etat.defilementSemaine
    val portee = rememberCoroutineScope()
    val aller = { l: LocalDate ->
        etat.lundiSemaine = l.toString()
        portee.launch { defilement.scrollToItem(0) }
        Unit
    }
    // Jour (AAAA-MM-JJ) pour lequel le choix du chantier est ouvert, null si fermé.
    var choix by rememberSaveable { mutableStateOf<String?>(null) }
    var export by rememberSaveable { mutableStateOf(false) }
    // Brouillon touché (hash), et s'il faut choisir son chantier (ADR 0018).
    var brouillon by rememberSaveable { mutableStateOf<String?>(null) }
    var rattacher by rememberSaveable { mutableStateOf(false) }
    val debut = LocalDate.parse(lundi)
    val t = etat.appareil.mesTotaux(debut.toString(), debut.plusDays(7).toString())
    val toutes = etat.appareil.mesJournees()
    val parJour = toutes.groupBy { it.jour }
    val noms = etat.chantiers().associate { it.id to it }
    val jours = (0L..6L).map { debut.plusDays(it) }
    val semaine = jours.flatMap { parJour[it.toString()].orEmpty() }
    val brouillons = toutes.filter { it.brouillon }

    Scaffold(
        containerColor = cf.fond,
        topBar = { BarreHaute("Ma semaine", null, null, etat, engrenage = { etat.vue = Vue.Parametres(etat.vue) }) },
        bottomBar = { BarreBasse(etat) },
    ) { p ->
        Box(Modifier.padding(p).fillMaxSize()) {
            Column(Modifier.fillMaxSize()) {
                Entete(cf, debut, semaine.size, t.total, t.surSite, t.trajetAtelier, t.trajetDomicile, t.trajetAutre,
                    { aller(debut.minusWeeks(1)) }, { aller(debut.plusWeeks(1)) })
                if (brouillons.isNotEmpty()) ARattacher(cf, brouillons.size) {
                    val b = brouillons.first()
                    etat.lundiSemaine = LocalDate.parse(b.jour).with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY)).toString()
                    brouillon = b.hash
                }
                // Balayage : doigt vers la droite = semaine précédente, vers la gauche = suivante.
                // Seul l'axe horizontal est écouté, le défilement vertical de la liste n'est pas gêné.
                val seuil = with(androidx.compose.ui.platform.LocalDensity.current) { 72.dp.toPx() }
                LazyColumn(Modifier.weight(1f).pointerInput(debut) {
                    var cumul = 0f
                    detectHorizontalDragGestures(
                        onDragStart = { cumul = 0f },
                        onDragEnd = {
                            if (cumul > seuil) aller(debut.minusWeeks(1)) else if (cumul < -seuil) aller(debut.plusWeeks(1))
                        },
                    ) { _, dx -> cumul += dx }
                }, state = defilement, contentPadding = androidx.compose.foundation.layout.PaddingValues(bottom = 72.dp)) {
                    jours.forEach { d ->
                        val js = parJour[d.toString()].orEmpty()
                        item(key = "j$d") { EnteteJour(cf, d, js.sumOf { it.totalMin }) { choix = d.toString() } }
                        if (js.isEmpty()) item(key = "r$d") { Rien(cf) { choix = d.toString() } }
                        else js.forEach { j ->
                            item(key = j.hash) {
                                Pointage(cf, j, noms[j.canal]) { if (j.brouillon) brouillon = j.hash else etat.vue = Vue.Fil(j.canal) }
                            }
                        }
                    }
                }
            }
            // L'export reste secondaire : un rond discret à gauche de la pilule Pointer.
            Row(Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 12.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Box(Modifier.size(48.dp).clip(CircleShape).background(cf.champ)
                    .clickable(onClickLabel = "Exporter mes heures") { export = true },
                    contentAlignment = Alignment.Center) {
                    Icon(Pictos.partage, "Exporter mes heures", Modifier.size(20.dp), tint = cf.texte)
                }
                Text(
                    "Pointer", color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.height(48.dp).clip(RoundedCornerShape(24.dp)).background(Orange)
                        .clickable { choix = LocalDate.now().toString() }
                        .padding(horizontal = 22.dp).wrapCentre(),
                )
            }
        }
    }
    if (export) ExporterHeures(etat, debut, toutes) { export = false }
    choix?.let { jour ->
        // Le dernier chantier où j'ai pointé passe en tête.
        val dernier = toutes.maxByOrNull { it.depart }?.canal
        val ouverts = etat.chantiers().filter { !it.clos }.sortedByDescending { it.id == dernier }
        Choix(cf, jour, ouverts, dernier, { choix = null }) { c ->
            choix = null
            // Sans chantier (null) : un brouillon, rattaché plus tard.
            etat.vue = Vue.Saisie(c?.id.orEmpty(), null, jour)
        }
    }
    brouillons.firstOrNull { it.hash == brouillon }?.let { b ->
        val fermer = { brouillon = null; rattacher = false }
        if (!rattacher) ActionsBrouillon(cf, b, fermer,
            rattacher = { rattacher = true },
            modifier = { fermer(); etat.vue = Vue.Saisie("", b, b.jour) },
            supprimer = { fermer(); etat.supprimerBrouillon(b.hash) })
        else {
            // Un chantier où j'ai déjà ma journée ce jour-là est grisé : le cœur la refuserait.
            val pris = toutes.filter { !it.brouillon && it.jour == b.jour }.map { it.canal }.toSet()
            Rattacher(cf, b, etat.chantiers().filter { !it.clos }, pris, etat.role == "responsable", fermer,
                creer = { fermer(); etat.brouillonARattacher = b.hash; etat.vue = Vue.NouveauChantier }) { c ->
                fermer(); etat.rattacher(b.hash, c.id)
            }
        }
    }
}

/** Bandeau sous l'en-tête : des brouillons attendent leur chantier. */
@Composable
private fun ARattacher(cf: CouleursFil, n: Int, ouvrir: () -> Unit) {
    Row(
        Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp).fillMaxWidth()
            .clip(RoundedCornerShape(14.dp)).background(fondBrouillon()).pointille(Orange, 14.dp)
            .clickable(onClick = ouvrir).padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("$n pointage${if (n > 1) "s" else ""} à rattacher", color = texteBrouillon(), fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            Text("Compté dans tes heures, sans chantier.", color = cf.texte, fontSize = 14.sp)
        }
        Text("›", color = cf.texte, fontSize = 18.sp)
    }
}

/** Une ligne de feuille : pastille, titre, sous-titre. */
@Composable
private fun LigneFeuille(cf: CouleursFil, pastille: String, titre: String, sous: String?, couleur: Color = cf.texte,
                         creuse: Boolean = false, actif: Boolean = true, droite: String? = null, action: () -> Unit) {
    Box(Modifier.fillMaxWidth().height(1.dp).background(cf.trait))
    Row(Modifier.fillMaxWidth().clickable(enabled = actif, onClick = action).padding(horizontal = 16.dp, vertical = 12.dp)
        .then(if (actif) Modifier else Modifier.alpha(0.45f)),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(
            Modifier.size(36.dp).then(if (creuse) Modifier.pointille(Orange, 18.dp) else Modifier.background(cf.avatar, CircleShape)),
            contentAlignment = Alignment.Center,
        ) { Text(pastille, color = if (creuse) Orange else if (couleur == cf.texte) cf.initiale else couleur, fontWeight = FontWeight.SemiBold) }
        Column(Modifier.weight(1f)) {
            Text(titre, color = couleur, fontSize = 15.sp)
            sous?.let { Text(it, color = cf.gris, fontSize = 13.sp) }
        }
        droite?.let { Text(it, color = cf.gris, fontSize = 13.sp) }
    }
}

@Composable
private fun Feuille(cf: CouleursFil, entete: String, fermer: () -> Unit, contenu: @Composable () -> Unit) {
    ModalBottomSheet(
        onDismissRequest = fermer, containerColor = cf.feuille, scrimColor = cf.voile, dragHandle = null,
        shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp),
    ) {
        Column(Modifier.navigationBarsPadding().padding(top = 8.dp, bottom = 12.dp)) {
            Text(entete, Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = cf.gris, fontSize = 13.sp)
            contenu()
        }
    }
}

private fun quand(j: Journee) =
    "${fJourLong.format(LocalDate.parse(j.jour))} · ${heureEspacee(j.depart)} – ${heureEspacee(j.retour)}"

@Composable
private fun ActionsBrouillon(cf: CouleursFil, b: Journee, fermer: () -> Unit,
                             rattacher: () -> Unit, modifier: () -> Unit, supprimer: () -> Unit) {
    Feuille(cf, quand(b) + " · brouillon" + if (b.note.isNotBlank()) "\n${b.note}" else "", fermer) {
        LigneFeuille(cf, "→", "Rattacher à un chantier", null, action = rattacher)
        LigneFeuille(cf, "✎", "Modifier", null, action = modifier)
        LigneFeuille(cf, "✕", "Supprimer le brouillon", "Reste dans l'historique signé", couleur = Rouge, action = supprimer)
    }
}

@Composable
private fun Rattacher(cf: CouleursFil, b: Journee, ouverts: List<org.pointage.app.Chantier>, pris: Set<String>,
                      responsable: Boolean, fermer: () -> Unit, creer: () -> Unit, choisir: (org.pointage.app.Chantier) -> Unit) {
    val d = LocalDate.parse(b.jour)
    Feuille(cf, "Rattacher le ${fJourLong.format(d)} (${hmEspace(b.surSiteMin)} sur site) à quel chantier ?", fermer) {
        ouverts.forEach { c ->
            val deja = c.id in pris
            LigneFeuille(cf, c.client.take(1).uppercase(), c.client,
                if (deja) "Journée déjà pointée ce jour-là" else c.detail.ifBlank { null }, actif = !deja) { choisir(c) }
        }
        if (responsable) LigneFeuille(cf, "+", "Créer un chantier", "Puis rattacher ce pointage", creuse = true, action = creer)
    }
}

/** Centre le texte d'une pilule de hauteur fixe. */
private fun Modifier.wrapCentre(): Modifier = this.then(Modifier.padding(vertical = 12.dp))

@Composable
private fun Entete(
    cf: CouleursFil, lundi: LocalDate, jours: Int, total: Long, surSite: Long, depot: Long, domicile: Long, autres: Long,
    precedente: () -> Unit, suivante: () -> Unit,
) {
    Column(Modifier.fillMaxWidth().background(cf.bande)) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Bouton("‹", "Semaine précédente", cf, precedente)
                Text(
                    "S${lundi.get(IsoFields.WEEK_OF_WEEK_BASED_YEAR)} · ${plage(lundi)}", Modifier.weight(1f),
                    color = cf.texte, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center,
                )
                Bouton("›", "Semaine suivante", cf, suivante)
            }
            Row(Modifier.fillMaxWidth().padding(top = 6.dp), verticalAlignment = Alignment.Bottom,
                horizontalArrangement = Arrangement.SpaceBetween) {
                Text(hmEspace(total), color = cf.texte, fontSize = 28.sp, fontWeight = FontWeight.Bold, style = tnum)
                Text("$jours jour${if (jours > 1) "s" else ""}", color = cf.gris, fontSize = 13.sp)
            }
            // Ce qui s'additionne : sur site + trajets = total. La pause est déjà retirée, elle figure sur chaque pointage.
            Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Puce(cf, Pictos.horloge, "Sur site", surSite)
                Puce(cf, Pictos.depot, "Trajets depuis le dépôt", depot)
                Puce(cf, Pictos.domicile, "Trajets depuis le domicile", domicile)
                if (autres > 0) Puce(cf, Pictos.trajet, "Autres trajets", autres)
            }
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(cf.trait))
    }
}

@Composable
private fun Bouton(texte: String, description: String, cf: CouleursFil, action: () -> Unit) {
    Box(
        Modifier.size(36.dp).clip(CircleShape).clickable(onClickLabel = description, onClick = action),
        contentAlignment = Alignment.Center,
    ) { Text(texte, color = cf.gris, fontSize = 22.sp) }
}

@Composable
private fun EnteteJour(cf: CouleursFil, jour: LocalDate, totalMin: Long, pointer: () -> Unit) {
    // Toucher la date ouvre le choix du chantier pour ce jour, qu'il ait déjà un pointage ou non.
    Row(Modifier.fillMaxWidth().clickable(onClickLabel = "Pointer ce jour", onClick = pointer)
        .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween) {
        Text(fJourListe.format(jour), color = cf.gris, fontSize = 14.sp)
        Row {
            if (totalMin > 0) Text(hmEspace(totalMin), color = cf.texte, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, style = tnum)
            Text("+", Modifier.padding(start = 12.dp), color = Orange, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
private fun Rien(cf: CouleursFil, pointer: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = pointer).padding(horizontal = 16.dp, vertical = 4.dp)) {
        Text("Rien", color = cf.placeholder, fontSize = 14.sp)
        Text("Pointer", Modifier.padding(start = 6.dp), color = Orange, fontSize = 14.sp)
    }
}

@Composable
private fun Pointage(cf: CouleursFil, j: Journee, chantier: org.pointage.app.Chantier?, ouvrir: () -> Unit) {
    Row(Modifier.padding(start = 16.dp, bottom = 6.dp).height(IntrinsicSize.Min).clickable(onClick = ouvrir)) {
        Box(Modifier.width(3.dp).fillMaxSize().then(if (j.brouillon) Modifier.traitPointille(Orange) else Modifier.background(Orange)))
        Column(Modifier.weight(1f).padding(start = 13.dp, end = 16.dp, top = 8.dp, bottom = 10.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text("${heureEspacee(j.depart)} – ${heureEspacee(j.retour)}", color = cf.texte, fontWeight = FontWeight.Bold, style = tnum, maxLines = 1)
                    // La pause se déduit des horaires : elle reste à côté d'eux, hors de la somme sur site + trajets.
                    if (j.pauseMin > 0) Puce(cf, Pictos.pause, "Pause", j.pauseMin)
                }
                Text(hmEspace(j.totalMin), color = cf.texte, fontWeight = FontWeight.SemiBold, style = tnum, maxLines = 1)
            }
            if (j.brouillon) Text(
                buildAnnotatedString {
                    withStyle(SpanStyle(color = texteBrouillon(), fontWeight = FontWeight.SemiBold)) { append("À rattacher") }
                    if (j.note.isNotBlank()) append(" · ${j.note}")
                },
                color = cf.gris, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
            ) else Text(
                (chantier?.let { c -> listOf(c.client, c.detail).filter { it.isNotBlank() }.joinToString(" · ") } ?: "Chantier") +
                    if (j.corrige) " · corrigé" else "",
                color = cf.gris, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Puce(cf, Pictos.horloge, "Sur site", j.surSiteMin)
                Puce(cf, Pictos.trajet, "Trajets", j.trajetAllerMin + j.trajetRetourMin)
            }
        }
    }
}

@Composable
private fun Choix(cf: CouleursFil, jour: String, ouverts: List<org.pointage.app.Chantier>, dernier: String?,
                  fermer: () -> Unit, choisir: (org.pointage.app.Chantier?) -> Unit) {
    val d = LocalDate.parse(jour)
    val titre = if (d == LocalDate.now()) "aujourd'hui" else "le ${fJourTitre.format(d)}"
    ModalBottomSheet(
        onDismissRequest = fermer, containerColor = cf.feuille, scrimColor = cf.voile, dragHandle = null,
        shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp),
    ) {
        Column(Modifier.navigationBarsPadding().padding(top = 8.dp, bottom = 12.dp)) {
            Text("Pointer $titre sur quel chantier ?", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = cf.gris, fontSize = 13.sp)
            LigneFeuille(cf, "?", "Sans chantier", "Brouillon, à rattacher plus tard", creuse = true) { choisir(null) }
            ouverts.forEach { c ->
                Box(Modifier.fillMaxWidth().height(1.dp).background(cf.trait))
                Row(Modifier.fillMaxWidth().clickable { choisir(c) }.padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Box(Modifier.size(36.dp).background(cf.avatar, CircleShape), contentAlignment = Alignment.Center) {
                        Text(c.client.take(1).uppercase(), color = cf.initiale, fontWeight = FontWeight.SemiBold)
                    }
                    Column(Modifier.weight(1f)) {
                        Text(c.client, color = cf.texte, fontSize = 15.sp)
                        if (c.detail.isNotBlank()) Text(c.detail, color = cf.gris, fontSize = 13.sp)
                    }
                    if (c.id == dernier) Text("dernier", color = cf.gris, fontSize = 13.sp)
                }
            }
        }
    }
}
