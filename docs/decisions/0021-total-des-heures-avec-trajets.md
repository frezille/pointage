# ADR 0021 : le total des heures compte tous les trajets

Date : 2026-12-28. Statut : accepté.

## Contexte

Le total de la semaine affichait le temps « sur site », trajets déduits, avec les trajets en détail. Un technicien qui additionne ses heures ne retrouvait pas son total. Décision de l'utilisateur : toutes les heures comptent, déplacement de quelque origine que ce soit ; seule la pause est soustraite.

## Décision

1. Total des heures d'une journée = retour − départ − pause (`Journee::total_min`). Trajets dépôt, domicile et autres y sont compris. Total = sur site + trajets.
2. Le « sur site » reste calculé (total − trajets) et s'affiche en détail. Les trajets restent qualifiés par lieu (dépôt, domicile, autres) : l'appli garde les faits, la qualification légale (L3121-4, heures supplémentaires) reste à l'employeur.
3. Les totaux d'une période se calculent sur le jour de la journée, comme les lignes affichées et exportées.
4. Exports : colonnes dans l'ordre du calcul (horaires, pause, total, dont sur site, dont trajets) ; la règle est écrite en tête du PDF. Le CSV de l'appli et celui de la console ont le même format.
5. Aucun changement du journal : le total est calculé, jamais saisi (ADR 0003).

## Conséquences

- Un tableur branché sur l'ancien ordre des colonnes du CSV est décalé.
- Les écrans de la console gardent leurs totaux « sur site » jusqu'à une maquette dédiée ; `total_min` est déjà dans l'API.
