# ADR 0022 : vue clients et machines, formulaires décrits en données

Date : 2026-12-30. Statut : proposé (maquette validée par l'utilisateur le 2026-12-30). Pas encore implémenté.

## Contexte

Le fil d'un chantier sert de fiche d'intervention, mais le suivi d'une machine est introuvable : l'ADR 0019 permet de retrouver ses chantiers par étiquette, sans écran pour le faire. Par ailleurs, le rapport d'intervention est aujourd'hui du texte libre dans le fil. L'utilisateur veut des formulaires façon outils du marché, d'abord un seul, fourni par l'entreprise et non modifiable, mais déjà décrit comme le seront les futurs formulaires modifiables, pour que l'éditeur s'ajoute sans migration.

## Décision

1. Une intervention reste un chantier. Pas de nouvel objet client ni machine : ils se déduisent des chantiers (ADR 0019 et 0020), sans catalogue.
2. Lot A, sans nouveau type d'événement : le cœur calcule la vue Clients, puis les machines d'un client (étiquettes, comparées par `equipements::cle`), puis l'historique d'une machine (ses chantiers, dernière visite, nombre d'interventions). Un client vide est listé à part pour être corrigé (ADR 0020). L'appli n'affiche que ce que le cœur renvoie.
3. Lot B, un modèle de formulaire est une donnée : `{ id, version, nom, champs: [{ id, libelle, type, options?, obligatoire? }] }`. Types de champs : `texte`, `texte_long`, `nombre`, `choix` (un seul), `cases` (plusieurs), `date`, `photos`, `signature`. L'id d'un champ ne change jamais ; un changement de modèle incrémente `version`.
4. Le formulaire fourni, « Rapport d'intervention » (`rapport-intervention`, version 1), est un fichier JSON embarqué dans le cœur, dans ce format. L'appli construit l'écran de saisie à partir du modèle, sans écran codé en dur. Pas d'éditeur dans ce lot.
5. Nouveau type connu `formulaire.reponse` (étage 2 de l'ADR 0003) : `canal`, `modele` (id), `version`, `machine` (étiquette du chantier, facultatif), `valeurs` (objet indexé par id de champ), `apercu`. Les photos et la signature sont des fichiers référencés par hash (ADR 0003, point 7). Émis par un membre de terrain sur un chantier non clôturé ; se corrige par `correction`, comme un pointage.
6. Validation dans le cœur : un modèle connu valide les valeurs contre sa version ; un modèle ou une version inconnus passent l'étage 1 seul, archivés et relayés, affichés par leur `apercu`.
7. Plus tard (hors lot) : `formulaire.modele`, un événement qui apporte un modèle de la bibliothèque de l'entreprise, dans le même format. Les réponses déjà saisies gardent la version avec laquelle elles ont été remplies.
8. `v` ne change pas (ADR 0003).

## Alternatives écartées

- Un catalogue de clients et de machines : une étape de plus pour le technicien et des données à maintenir (déjà écarté par l'ADR 0019).
- Un écran de formulaire codé en dur, éditeur plus tard : obligerait à migrer les réponses déjà saisies.
- Un schéma de formulaire externe (type JSON Schema) : trop large pour huit types de champs, et une dépendance de plus.

## Conséquences

- Compatibilité : un ancien pair archive `formulaire.reponse` comme type inconnu de terrain et affiche son aperçu.
- Le PDF d'intervention (lot B) et l'export de l'historique d'une machine se calculent dans le cœur.
- Le compteur de la machine, la marque et le n° de série de la maquette ne sont pas dans le lot A : ils viendront comme champs du formulaire, pas comme fiche machine (à confirmer avec l'utilisateur).
- Une étiquette mal orthographiée sépare l'historique d'une machine : le renommage est au backlog (docs/backlog/console.md).
