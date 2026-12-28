# ADR 0018 : pointage brouillon, sans chantier

Date : 2026-12-17. Statut : accepté.

## Contexte

Une journée (`pointage.journee`) vise toujours un chantier existant, et un chantier exige un client à sa création. Pour pointer ses heures tout de suite alors que le chantier est encore flou (client ou machine inconnus), il fallait d'abord créer un chantier complet. Rien ne permet de compléter un chantier après coup.

## Décision

1. Nouveau type connu `pointage.brouillon` (étage 2 de l'ADR 0003), émis par un membre de terrain. Corps : celui d'une journée sans `canal` (jour, départ, retour, trajets, pause, `note` facultative de 500 caractères, `apercu`). Mêmes contrôles d'horaires qu'une journée ; un `canal` est refusé.
2. Modifier un brouillon : un nouveau `pointage.brouillon` avec `remplace` (hash du brouillon d'origine, jamais d'une modification) et le corps complet. Supprimer : `remplace` et `annule: true`. Seul l'auteur touche à ses brouillons, et seulement s'ils sont encore ouverts.
3. Rattacher : publier une vraie `pointage.journee` sur le chantier, avec le champ facultatif `brouillon` (hash d'origine). Admis une seule fois, par l'auteur du brouillon, sur un brouillon ni supprimé ni déjà rattaché. Le cœur construit ce corps (`corps_rattachement`).
4. Calcul des heures : un brouillon ouvert compte dans les journées de son auteur, avec `brouillon` vrai et un `canal` vide ; il sort de la liste une fois supprimé ou rattaché (la journée prend le relais). Une `correction` ne vise jamais un brouillon. À l'export, sa colonne Chantier vaut « À rattacher ».
5. `v` ne change pas (ADR 0003).

## Alternatives écartées

- Rendre `canal` facultatif dans `pointage.journee` : un ancien pair refuserait ces journées, et la chaîne de l'auteur resterait bloquée chez lui (chaque événement suivant attend son prédécesseur). Un type ne change pas de sens (docs/types.md).
- Rattacher par une `correction` du brouillon : un ancien pair la refuserait (« l'original n'est pas un pointage »), même blocage.
- Chantier « à compléter » rempli plus tard : écarté par l'utilisateur, qui veut pointer sans chantier du tout.

## Conséquences

- Compatibilité : un ancien pair (nœud ou téléphone pas à jour) archive `pointage.brouillon` comme type inconnu, et admet la journée de rattachement en ignorant son champ `brouillon`. Rien ne se bloque pendant la mise à jour. Seule différence : l'ancien code ne compte pas les brouillons dans les heures tant qu'ils ne sont pas rattachés.
- Un brouillon n'a pas de fil : il ne se voit que dans « Ma semaine » de son auteur et dans les heures de la console.
- Rattacher à un chantier où l'auteur a déjà sa journée ce jour-là est refusé (règle de doublon des journées) ; l'appli grise ce chantier.
