# ADR 0020 : corriger le client et le motif d'un chantier

Date : 2026-12-17. Statut : accepté.

## Contexte

Le client et le motif d'un chantier sont fixés à sa création. Une faute de frappe dans le client, ou un motif qui change une fois sur place (un dépannage qui devient une modification), restent à vie. La barre du fil était aussi chargée (Infos, Clôturer, Synchroniser) et coupait le motif.

## Décision

1. Nouveau type connu `canal.modification` (étage 2 de l'ADR 0003) : `canal`, puis `client` et/ou `motif`, et `apercu`. Admis sur un chantier non clôturé. Le motif est corrigé par tout membre de terrain, puisque le technicien sur place sait ce qu'il fait. Le client est corrigé par un responsable seulement (choix de l'utilisateur). Un client fait 1 à 200 caractères ; un motif 200 au plus et peut être vidé.
2. La fiche d'un chantier (client, motif, équipements) se calcule dans le cœur (`core/src/chantiers.rs`), la dernière correction du journal l'emporte. Les équipements connus et la liste des clients suivent le client corrigé.
3. Appli : la feuille Infos (bouton ⓘ du fil) regroupe client, motif et équipements, avec un bouton Enregistrer, puis Clôturer ou Rouvrir en bas pour un responsable. Clôturer quitte la barre du haut.
4. `v` ne change pas (ADR 0003).

## Alternatives écartées

- Une `correction` du `canal.creation` : un ancien pair la refuserait (« l'original n'est pas un pointage ») et bloquerait la chaîne de l'auteur.
- Une liste des clients à part (renommer, fusionner) : reportée par l'utilisateur. Corriger le client d'un chantier suffit pour une faute de frappe (docs/backlog/console.md).

## Conséquences

- Compatibilité : un ancien pair archive `canal.modification` comme type inconnu de terrain et affiche son aperçu (« Chantier corrigé : motif Maintenance »). Son en-tête garde l'ancien client et l'ancien motif jusqu'à sa mise à jour.
- Rien ne s'efface : l'historique des corrections reste lisible dans le fil.
