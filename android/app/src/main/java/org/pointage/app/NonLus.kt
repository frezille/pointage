package org.pointage.app

import org.json.JSONObject

/** Types d'événements qui comptent comme nouveauté dans la liste des chantiers. */
private val TYPES_NON_LUS = setOf("message.texte", "message.photo", "pointage.journee")

/**
 * Nombre de nouveautés d'un chantier : événements d'autres auteurs arrivés après le dernier vu.
 * `fil` est dans l'ordre d'insertion local (donc d'arrivée, même hors ordre) ; `vu` est le hash du
 * dernier événement vu. Sans `vu` connu (ou introuvable), tout ce qui est d'un autre auteur compte.
 */
fun compterNonLus(fil: List<JSONObject>, vu: String?, moi: String): Int {
    val debut = fil.indexOfFirst { it.optString("hash") == vu } + 1
    return fil.drop(debut).count { it.optString("type") in TYPES_NON_LUS && it.optString("auteur") != moi }
}
