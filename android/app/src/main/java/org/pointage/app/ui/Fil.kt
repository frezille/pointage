package org.pointage.app.ui

import androidx.compose.foundation.layout.fillMaxWidth as pleine
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import org.pointage.app.Etat
import org.pointage.app.Vue
import org.pointage.app.lirePhoto
import androidx.compose.ui.graphics.asImageBitmap
import java.time.Instant
import java.time.LocalDate
import uniffi.pointage_ffi.Journee

/** Le fil d'un chantier : une discussion où chaque événement est une bulle. */
@Composable
fun Fil(etat: Etat, canal: String) {
    val chantier = etat.chantiers().firstOrNull { it.id == canal }
    val evs = etat.fil(canal)
    // Journées dans leur état courant (corrections appliquées), par hash d'origine.
    val journees = remember(evs.size) { etat.appareil.journeesDuCanal(canal).associateBy { it.hash } }
    val parHash = remember(evs.size) { evs.associateBy { it.optString("hash") } }
    // Journées annulées : une correction « annule » dans le journal suffit, la bulle reste.
    val annulees = remember(evs.size) {
        evs.filter { it.optString("type") == "correction" && it.optJSONObject("corps")?.optBoolean("annule") == true }
            .map { it.optJSONObject("corps")?.optString("ref").orEmpty() }.toSet()
    }
    var choix by remember { mutableStateOf<Journee?>(null) }
    var infos by remember { mutableStateOf(false) }
    val liste = rememberLazyListState()
    LaunchedEffect(evs.size) { if (evs.isNotEmpty()) liste.scrollToItem(evs.size - 1) }
    LaunchedEffect(canal) { etat.afficherFil(canal) }
    // Fil visible : ce qui arrive est lu aussitôt.
    LaunchedEffect(evs.size) { etat.marquerVu(canal) }
    // Le clavier s'ouvre : on garde le dernier message visible.
    val clavier = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    LaunchedEffect(clavier) { if (clavier && evs.isNotEmpty()) liste.scrollToItem(maxOf(0, liste.layoutInfo.totalItemsCount - 1)) }
    Scaffold(
        topBar = { BarreHaute(chantier?.client ?: "Chantier", chantier?.detail, { etat.retour() }, etat) {
            if (chantier != null) IconButton({ infos = true }) { Icon(Pictos.info, "Infos du chantier") }
        } },
        bottomBar = { if (chantier?.clos == false) BarreSaisie(etat, canal) else Text("Chantier clôturé.", Modifier.navigationBarsPadding().padding(16.dp)) },
    ) { p ->
        LazyColumn(
            Modifier.padding(p).fillMaxWidth().background(couleursFil().fond),
            state = liste,
            verticalArrangement = Arrangement.spacedBy(3.dp),
            contentPadding = androidx.compose.foundation.layout.PaddingValues(10.dp),
        ) {
            etat.message?.let { item { Text(it, color = MaterialTheme.colorScheme.error) } }
            // Chantier clôturé dont les messages ne sont pas encore là (ADR 0012).
            if (chantier?.clos == true && etat.messagesEnAttente(canal)) {
                item { Text(if (etat.occupe) "Chargement des messages…" else "Messages à charger : ↻", color = couleursFil().gris, fontSize = 14.sp) }
            }
            itemsIndexed(evs, key = { _, e -> e.optString("hash") }) { i, e ->
                val prec = evs.getOrNull(i - 1)
                val jour = jourDe(e)
                val nouveauJour = prec == null || jourDe(prec) != jour
                if (nouveauJour) SeparateurJour(jour)
                // Le nom ne s'affiche que quand l'auteur change (ou après un séparateur ou une ligne système).
                val avecNom = nouveauJour || prec?.optString("auteur") != e.optString("auteur") || estSysteme(prec)
                Bulle(etat, e, avecNom, journees, parHash, annulees) { choix = it }
            }
        }
    }
    if (infos && chantier != null) InfosChantier(etat, chantier) { infos = false }
    choix?.let { j -> ActionsJournee(etat, j, chantier?.let { c -> listOf(c.client, c.detail).filter { it.isNotBlank() }.joinToString(" · ") }.orEmpty()) { choix = null } }
}

private fun jourDe(e: JSONObject): LocalDate = Instant.ofEpochMilli(e.optLong("ts")).atZone(zone).toLocalDate()

private fun estSysteme(e: JSONObject?) =
    e?.optString("type") in setOf("canal.creation", "canal.cloture", "canal.reouverture", "canal.equipement", "canal.modification", "correction", "membre.role")

/** Barre du bas : message, et le gros bouton Pointer tant que le champ est vide. */
@Composable
private fun BarreSaisie(etat: Etat, canal: String) {
    var texte by remember { mutableStateOf("") }
    val choisirPhoto = androidx.activity.compose.rememberLauncherForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia(),
    ) { uri -> if (uri != null) etat.envoyerPhoto(canal, uri) }
    Row(
        Modifier.fillMaxWidth().background(couleursFil().saisie)
            // Clavier ouvert : la barre remonte au-dessus ; sinon, au-dessus de la barre de navigation.
            .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime))
            .padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        IconButton({
            choisirPhoto.launch(androidx.activity.result.PickVisualMediaRequest(
                androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia.ImageOnly))
        }, enabled = !etat.occupe) { Icon(Pictos.photo, "Photo", tint = couleursFil().gris) }
        IconButton({ etat.vue = Vue.Formulaire(canal) }, enabled = !etat.occupe) { Icon(Pictos.formulaire, "Formulaire", tint = couleursFil().gris) }
        Champ(texte, { texte = it.take(2000) }, Modifier.weight(1f), indice = "Message", uneLigne = false, coins = 22.dp)
        if (texte.isNotBlank()) {
            Button(
                { etat.envoyerMessage(canal, texte.trim()) { texte = "" } },
                Modifier.height(52.dp), enabled = !etat.occupe,
                colors = ButtonDefaults.buttonColors(containerColor = Cobalt, contentColor = Color.White),
            ) { Icon(Pictos.envoyer, "Envoyer") }
        } else {
            Button(
                { etat.vue = Vue.Saisie(canal) },
                Modifier.height(52.dp), shape = RoundedCornerShape(26.dp),
                colors = ButtonDefaults.buttonColors(containerColor = Orange, contentColor = Color.White),
            ) { Text("Pointer", fontWeight = FontWeight.Bold, fontSize = 16.sp) }
        }
    }
}

/** Un élément du fil : nom hors de la bulle (autres membres, au changement d'auteur), heure au toucher. */
@Composable
private fun Bulle(
    etat: Etat, e: JSONObject, avecNom: Boolean, journees: Map<String, Journee>,
    parHash: Map<String, JSONObject>, annulees: Set<String>, choisir: (Journee) -> Unit,
) {
    val hash = e.optString("hash")
    val auteur = e.optString("auteur")
    val moi = auteur == etat.moi
    val ts = e.optLong("ts")
    val c = e.optJSONObject("corps") ?: JSONObject()
    // Plusieurs bulles peuvent être dépliées : l'état est propre à chaque bulle (clé du fil = hash).
    var deplie by remember(hash) { mutableStateOf(false) }
    val envoye = hash in etat.envoyes
    val qui = if (avecNom && !moi) etat.nom(auteur) else null
    val bascule = { deplie = !deplie }
    when (e.optString("type")) {
        "correction" -> Systeme(phraseCorrection(etat, e, parHash[c.optString("ref")]), ts, deplie, bascule)
        "canal.creation", "canal.cloture", "canal.reouverture", "canal.equipement", "canal.modification", "membre.role" ->
            Systeme(AnnotatedString(apercu(etat, e, vous = true)), ts, deplie, bascule)
        "pointage.journee" -> {
            val j = journees[hash]
            // Toucher la bulle ouvre la feuille : mes pointages, ou tous si je suis responsable (règle du cœur).
            val peutCorriger = moi || etat.role == "responsable"
            Rangee(moi, qui, quand(ts), deplie) {
                if (j != null && hash !in annulees) BullePointage(j, moi, envoye, deplie, bascule) { if (peutCorriger) choisir(j) }
                else BullePointageAnnule(moi, envoye, c, bascule)
            }
        }
        "formulaire.reponse" -> Rangee(moi, qui, quand(ts), deplie) { BulleFormulaire(etat, moi, envoye, c, bascule) }
        "message.photo" -> Rangee(moi, qui, quand(ts), deplie) {
            BullePhoto(etat, moi, envoye, c.optString("fichier"), c.optString("legende"), bascule)
        }
        "message.texte" -> Rangee(moi, qui, quand(ts), deplie) {
            Message(moi, envoye, c.optString("texte"), inconnu = false, bascule)
        }
        else -> Rangee(moi, qui, quand(ts), deplie) {
            Message(moi, envoye, c.optString("apercu").ifBlank { e.optString("type") },
                inconnu = e.optString("type") != "pointage", bascule)
        }
    }
}

/** Nom au-dessus (gris), contenu, puis heure en petit si dépliée, le tout aligné du côté de l'auteur. */
@Composable
private fun Rangee(moi: Boolean, qui: String?, quand: String, deplie: Boolean, contenu: @Composable () -> Unit) {
    Column(Modifier.pleine(), horizontalAlignment = if (moi) Alignment.End else Alignment.Start) {
        if (qui != null) Text(qui, Modifier.padding(start = 10.dp, top = 6.dp, bottom = 2.dp), fontSize = 13.sp,
            color = couleursFil().gris)
        contenu()
        if (deplie) Text(quand, Modifier.padding(horizontal = 8.dp, vertical = 2.dp), fontSize = 12.sp,
            color = couleursFil().gris)
    }
}

/** Heure ; précédée du jour quand ce n'est pas aujourd'hui. */
private fun quand(ts: Long): String {
    val jour = Instant.ofEpochMilli(ts).atZone(zone).toLocalDate()
    return if (jour == LocalDate.now(zone)) heure(ts) else "${jourCourt(ts)} · ${heure(ts)}"
}

/** Séparateur de jour : simple texte gris, centré. */
@Composable
private fun SeparateurJour(jour: LocalDate) {
    val aujourdhui = LocalDate.now(zone)
    val texte = when (jour) {
        aujourdhui -> "Aujourd'hui"
        aujourdhui.minusDays(1) -> "Hier"
        else -> jourLong(jour)
    }
    Box(Modifier.pleine().padding(top = 6.dp), contentAlignment = Alignment.Center) {
        Text(texte, fontSize = 12.sp, color = couleursFil().gris)
    }
}

/** Horloge : pas encore parti ; coche : confirmé par le nœud ou déposé dans la boîte. */
@Composable
private fun Statut(envoye: Boolean, modifier: Modifier = Modifier, couleur: Color = couleursFil().gris) {
    Icon(if (envoye) Pictos.coche else Pictos.horloge, if (envoye) "Envoyé" else "En attente", modifier.size(14.dp), tint = couleur)
}

/**
 * Bulle commune : neutre, sans bordure ni ombre, coin côté auteur réduit.
 * Pour mes bulles, le statut occupe le bas à droite de la dernière ligne (marge de 30 dp réservée), sauf photo (statut=false).
 */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun Coque(
    moi: Boolean, envoye: Boolean, bascule: () -> Unit, actions: (() -> Unit)? = null,
    debut: Dp = 11.dp, haut: Dp = 7.dp, bas: Dp = 5.dp, fin: Dp = 11.dp, statut: Boolean = true,
    contenu: @Composable () -> Unit,
) {
    val cf = couleursFil()
    val forme = RoundedCornerShape(
        topStart = if (moi) 14.dp else 4.dp, topEnd = if (moi) 4.dp else 14.dp, bottomStart = 14.dp, bottomEnd = 14.dp,
    )
    val fond = if (moi) cf.mesBulles else cf.autresBulles
    Box(
        Modifier.widthIn(max = 300.dp).clip(forme).background(fond)
            .combinedClickable(onClick = bascule, onLongClick = actions),
    ) {
        Box(Modifier.padding(
            start = debut, top = haut, bottom = bas,
            end = if (moi && statut) maxOf(fin, 30.dp) else fin,
        )) { contenu() }
        if (moi && statut) Statut(envoye, Modifier.align(Alignment.BottomEnd).padding(end = 9.dp, bottom = 7.dp))
    }
}

/** Statut en blanc sur un petit fond sombre semi-transparent, superposé à l'image. */
@Composable
private fun StatutPhoto(envoye: Boolean, modifier: Modifier) {
    Box(modifier.clip(RoundedCornerShape(8.dp)).background(Color.Black.copy(alpha = 0.45f)).padding(horizontal = 4.dp, vertical = 2.dp)) {
        Statut(envoye, couleur = Color.White)
    }
}

/** Photo aux coins arrondis dans la bulle ; au toucher de la photo, plein écran ; légende dessous. */
@Composable
private fun BullePhoto(etat: Etat, moi: Boolean, envoye: Boolean, fichier: String, legende: String, bascule: () -> Unit) {
    val contexte = androidx.compose.ui.platform.LocalContext.current
    // Relue quand la synchro a fini (etat.occupe repasse à faux) : la photo téléchargée apparaît.
    val vignette = remember(fichier, etat.occupe) { lirePhoto(contexte, fichier, 400) }
    var plein by remember { mutableStateOf(false) }
    Coque(moi, envoye, bascule, debut = 3.dp, haut = 3.dp, bas = 3.dp, fin = 3.dp, statut = false) {
        Column {
            Box {
                if (vignette != null) {
                    // La bulle épouse l'image : largeur d'affichage plafonnée à 240 dp, ratio conservé.
                    val largeur = minOf(240.dp, with(androidx.compose.ui.platform.LocalDensity.current) { vignette.width.toDp() })
                    androidx.compose.foundation.Image(
                        vignette.asImageBitmap(), "Photo",
                        Modifier.width(largeur).aspectRatio(vignette.width.toFloat() / vignette.height)
                            .clip(RoundedCornerShape(11.dp)).clickable { plein = true },
                    )
                } else Text("Photo en attente", Modifier.padding(12.dp), fontSize = 15.sp, color = couleursFil().texte)
                if (moi && legende.isBlank()) StatutPhoto(envoye, Modifier.align(Alignment.BottomEnd).padding(5.dp))
            }
            if (legende.isNotBlank()) Row(Modifier.padding(start = 8.dp, top = 4.dp, end = 6.dp, bottom = 2.dp),
                verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(legende, Modifier.weight(1f, fill = false), fontSize = 15.sp, color = couleursFil().texte)
                if (moi) Statut(envoye)
            }
        }
    }
    if (plein) {
        val grande = remember(fichier) { lirePhoto(contexte, fichier, 1600) }
        androidx.compose.ui.window.Dialog({ plein = false }) {
            if (grande != null) androidx.compose.foundation.Image(
                grande.asImageBitmap(), "Photo", Modifier.fillMaxWidth().clickable { plein = false },
            )
        }
    }
}

/** Phrase de correction : « Vous avez corrigé le pointage du mer. 10 déc. · motif », date en couleur texte. */
@Composable
private fun phraseCorrection(etat: Etat, e: JSONObject, orig: JSONObject?): AnnotatedString {
    val c = e.optJSONObject("corps") ?: JSONObject()
    val verbe = if (c.optBoolean("annule")) "annulé" else "corrigé"
    val auteur = e.optString("auteur")
    val proprio = orig?.optString("auteur").orEmpty()
    val jour = orig?.optJSONObject("corps")?.optString("jour")?.let { runCatching { LocalDate.parse(it) }.getOrNull() }
    val debut = when {
        auteur == etat.moi && (proprio == etat.moi || proprio.isEmpty()) -> "Vous avez $verbe le pointage"
        auteur == etat.moi -> "Vous avez $verbe le pointage de ${etat.nom(proprio)}"
        proprio == etat.moi -> "${etat.nom(auteur)} a $verbe votre pointage"
        else -> "${etat.nom(auteur)} a $verbe le pointage de ${etat.nom(proprio)}"
    }
    val texte = couleursFil().texte
    return buildAnnotatedString {
        append(debut)
        if (jour != null) { append(" du "); withStyle(SpanStyle(color = texte)) { append(jourCourt(jour)) } }
        append(" · ${c.optString("motif")}")
    }
}

/** Ligne système (création, clôture, correction) : texte gris centré, sans pastille. */
@Composable
private fun Systeme(texte: AnnotatedString, ts: Long, deplie: Boolean, bascule: () -> Unit) {
    Column(Modifier.pleine().clickable(onClick = bascule), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(texte, Modifier.padding(vertical = 6.dp), fontSize = 13.sp, textAlign = TextAlign.Center,
            color = couleursFil().gris)
        if (deplie) Text(quand(ts), fontSize = 12.sp, color = couleursFil().gris)
    }
}

@Composable
private fun Message(moi: Boolean, envoye: Boolean, texte: String, inconnu: Boolean, bascule: () -> Unit) {
    Coque(moi, envoye, bascule) {
        Column {
            Text(texte, fontSize = 16.sp, color = couleursFil().texte)
            if (inconnu) Text("Contenu pas encore pris en charge. Mettre à jour l'appli.", fontSize = 12.sp,
                color = couleursFil().gris)
        }
    }
}

/** Point orange, la seule couleur de la bulle de pointage. */
@Composable
private fun LigneHeures(heures: String, barre: Boolean) {
    val cf = couleursFil()
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        Box(Modifier.size(7.dp).clip(CircleShape).background(if (barre) Color(0xFF3A4250) else Orange))
        Text(heures, fontSize = 16.sp, fontWeight = FontWeight.Bold, color = if (barre) cf.gris else cf.texte,
            style = androidx.compose.ui.text.TextStyle(fontFeatureSettings = "tnum"),
            textDecoration = if (barre) TextDecoration.LineThrough else null)
    }
}

/** Pointage : une bulle comme les autres. Toucher : détail et heure ; appui long : actions. */
@Composable
private fun BullePointage(j: Journee, moi: Boolean, envoye: Boolean, deplie: Boolean, bascule: () -> Unit, actions: () -> Unit) {
    val gris = couleursFil().gris
    Coque(moi, envoye, bascule, actions) {
        Column {
            LigneHeures("${heureEspacee(j.depart)} – ${heureEspacee(j.retour)}", barre = false)
            Text("${hmEspace(j.surSiteMin)} sur site" + if (j.corrige) " · corrigé" else "", fontSize = 13.sp, color = gris)
            if (deplie) {
                Text("Départ ${LIEUX[j.lieuDepart]?.lowercase()}, retour ${LIEUX[j.lieuRetour]?.lowercase()}" +
                    " · trajets ${j.trajetAllerMin} / ${j.trajetRetourMin} min · pause ${j.pauseMin} min",
                    Modifier.padding(top = 2.dp), fontSize = 13.sp, color = gris)
            }
        }
    }
}

/** Formulaire rempli : carte au contour orange, lignes « libellé : valeur » d'après le modèle de sa version. */
@Composable
private fun BulleFormulaire(etat: Etat, moi: Boolean, envoye: Boolean, c: JSONObject, bascule: () -> Unit) {
    val cf = couleursFil()
    val modele = remember(c.optString("modele"), c.optInt("version")) { etat.modeleFormulaire(c.optString("modele"), c.optInt("version")) }
    val valeurs = c.optJSONObject("valeurs") ?: JSONObject()
    Coque(moi, envoye, bascule) {
        Column(Modifier.border(2.dp, Orange, RoundedCornerShape(10.dp)).padding(8.dp)) {
            val titre = modele?.optString("nom") ?: c.optString("apercu").ifBlank { "Formulaire" }
            Text(titre + c.optString("machine").let { if (it.isBlank()) "" else " · $it" }, fontSize = 13.sp, fontWeight = FontWeight.Bold, color = Orange)
            if (modele == null) Text("Modèle pas encore pris en charge. Mettre à jour l'appli.", fontSize = 12.sp, color = cf.gris)
            else {
                val champs = modele.optJSONArray("champs")
                for (i in 0 until (champs?.length() ?: 0)) {
                    val champ = champs!!.getJSONObject(i)
                    val v = valeurs.opt(champ.optString("id")) ?: continue
                    val texte = valeurTexte(v)
                    Row(Modifier.padding(top = 3.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(champ.optString("libelle"), color = cf.gris, fontSize = 14.sp)
                        Text(texte, color = cf.texte, fontSize = 14.sp)
                    }
                }
            }
        }
    }
}

/** Valeur d'un champ pour l'affichage : liste de cases en une phrase, nombre sans « .0 ». */
fun valeurTexte(v: Any): String = when (v) {
    is org.json.JSONArray -> (0 until v.length()).joinToString(", ") { v.optString(it) }
    is Double -> if (v % 1.0 == 0.0) v.toLong().toString() else v.toString()
    else -> v.toString()
}

/** Pointage annulé : même bulle, heures barrées (relues dans l'événement d'origine). */
@Composable
private fun BullePointageAnnule(moi: Boolean, envoye: Boolean, corps: JSONObject, bascule: () -> Unit) {
    val dep = corps.optJSONObject("depart")?.optLong("heure") ?: 0L
    val ret = corps.optJSONObject("retour")?.optLong("heure") ?: 0L
    Coque(moi, envoye, bascule) {
        Column {
            LigneHeures("${heureEspacee(dep)} – ${heureEspacee(ret)}", barre = true)
            Text("annulé", fontSize = 13.sp, color = couleursFil().gris)
        }
    }
}


/** Feuille du bas : résumé de la journée, puis Corriger (saisie pré-remplie) ou Annuler la journée (avec motif). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ActionsJournee(etat: Etat, j: Journee, chantier: String, fermer: () -> Unit) {
    val cf = couleursFil()
    var motif by remember { mutableStateOf("") }
    var annulation by remember { mutableStateOf(false) }
    val date = runCatching { jourCourt(LocalDate.parse(j.jour)) }.getOrDefault(j.jour)
    val lieu = { l: String -> LIEUX[l]?.lowercase().orEmpty() }
    val pilule = RoundedCornerShape(23.dp)
    ModalBottomSheet(
        onDismissRequest = fermer, containerColor = cf.feuille, scrimColor = cf.voile,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp),
        dragHandle = { Box(Modifier.padding(top = 10.dp, bottom = 12.dp).size(36.dp, 4.dp).background(cf.interrupteurOff, RoundedCornerShape(2.dp))) },
    ) {
        Column(Modifier.navigationBarsPadding().padding(bottom = 16.dp)) {
            Text("Pointage · $date", Modifier.padding(horizontal = 16.dp), color = cf.texte, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Text(chantier, Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp), color = cf.gris, fontSize = 13.sp)
            val tnum = androidx.compose.ui.text.TextStyle(fontFeatureSettings = "tnum")
            Column(Modifier.padding(horizontal = 16.dp).pleine().clip(RoundedCornerShape(12.dp)).background(cf.fond).padding(12.dp)) {
                Row(Modifier.pleine(), verticalAlignment = Alignment.CenterVertically) {
                    Text("${heureEspacee(j.depart)} – ${heureEspacee(j.retour)}", Modifier.weight(1f), color = cf.texte,
                        fontSize = 20.sp, fontWeight = FontWeight.Bold, style = tnum)
                    Text("${hmEspace(j.surSiteMin)} sur site", color = cf.texte, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, style = tnum)
                }
                Text("Départ ${lieu(j.lieuDepart)} · retour ${lieu(j.lieuRetour)}",
                    Modifier.padding(top = 4.dp), color = cf.gris, fontSize = 13.sp, style = tnum)
                Text("Pause ${hmCourt(j.pauseMin)} · trajets ${j.trajetAllerMin} / ${j.trajetRetourMin} min",
                    Modifier.padding(top = 4.dp), color = cf.gris, fontSize = 13.sp, style = tnum)
            }
            if (!annulation) {
                Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Bouton("Corriger", Orange, Color.White, pilule, true) { fermer(); etat.vue = Vue.Saisie(j.canal, j) }
                    Bouton("Annuler la journée", cf.champ, cf.texte, pilule, true) { annulation = true }
                    TextButton(fermer, Modifier.pleine().height(36.dp)) { Text("Fermer", color = cf.gris, fontSize = 15.sp) }
                }
            } else {
                Champ(motif, { motif = it }, Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp), indice = "Motif",
                    aide = "Le pointage reste dans le journal, marqué annulé.")
                Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Bouton("Annuler la journée", Orange, Color.White, pilule, motif.isNotBlank() && !etat.occupe) {
                        val corps = JSONObject().put("ref", j.hash).put("annule", true).put("motif", motif.trim())
                        etat.emettre("correction", corps) { fermer() }
                    }
                    TextButton({ annulation = false }, Modifier.pleine().height(36.dp)) { Text("Retour", color = cf.gris, fontSize = 15.sp) }
                }
            }
        }
    }
}

/** Pilule pleine largeur de la feuille ; grisée (40 %) quand elle est inactive. */
@Composable
private fun Bouton(texte: String, fond: Color, encre: Color, forme: RoundedCornerShape, actif: Boolean, clic: () -> Unit) {
    Button(clic, Modifier.pleine().height(46.dp), enabled = actif, shape = forme,
        colors = ButtonDefaults.buttonColors(containerColor = fond, contentColor = encre,
            disabledContainerColor = fond.copy(alpha = 0.4f), disabledContentColor = encre.copy(alpha = 0.6f))) {
        Text(texte, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
}

/** « 1 h » ou « 1 h 30 » ; « 45 min » sous l'heure. */
private fun hmCourt(min: Long): String = when {
    min < 60 -> "$min min"
    min % 60 == 0L -> "${min / 60} h"
    else -> hmEspace(min)
}
