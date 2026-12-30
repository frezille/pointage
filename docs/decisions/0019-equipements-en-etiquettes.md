# ADR 0019 : équipements d'un chantier en étiquettes

Date : 2026-12-17. Statut : accepté.

## Contexte

Un chantier n'avait qu'un texte libre `equipement`. Une intervention touche souvent plusieurs machines, et le même équipement se retape à chaque chantier avec des orthographes différentes, ce qui empêche de retrouver l'historique d'une machine.

## Décision

1. `canal.creation` reçoit un champ facultatif `equipements` : 1 à 10 noms, 80 caractères au plus chacun, sans doublon. Deux noms qui ne diffèrent que par la casse, les accents ou les espaces sont le même équipement. Le champ `equipement` reste rempli avec les noms joints par « · ».
2. Nouveau type connu `canal.equipement` (étage 2 de l'ADR 0003) : `canal`, `ajoute` (mêmes règles), `apercu`. Émis par un membre de terrain (technicien ou responsable) sur un chantier non clôturé. Pas de retrait pour l'instant.
3. Pas de catalogue : les équipements connus d'un client se déduisent de ses chantiers. Un ancien chantier compte pour une étiquette, son texte n'est pas découpé (« Ligne 3/4 » doit rester entier). Les propositions ne montrent que les équipements du client du chantier (choix de l'utilisateur).
4. Tout est dans le cœur (`core/src/equipements.rs`) : corps des événements, suggestions, nettoyage et doublons d'une saisie. L'appli n'affiche que ce que le cœur renvoie.
5. `v` ne change pas (ADR 0003).

## Alternatives écartées

- Remplacer `equipement` par une liste : une ancienne version afficherait un chantier sans équipement. Le texte joint garde un affichage correct partout.
- Un type `equipement.creation` pour un catalogue partagé : une étape de plus pour le technicien, et un catalogue à maintenir. Les chantiers suffisent.
- Découper les anciens textes sur « , », « / » ou « et » : casse des noms réels.
- Proposer les équipements des autres clients : écarté par l'utilisateur.

## Conséquences

- Compatibilité : un ancien pair ne contrôle que le client d'un `canal.creation` et ignore `equipements`. Il archive `canal.equipement` comme type inconnu de terrain et affiche son aperçu. Rien ne se bloque pendant la mise à jour.
- Le calcul des propositions relit les événements du journal à chaque frappe. C'est suffisant pour une PME de cinq techniciens. Il faudra un index si le journal grossit beaucoup.
- Une étiquette mal tapée reste. Le retrait ou le renommage par un responsable est au backlog (docs/backlog/console.md).
