# ADR 0003 : types d'événements extensibles et pointage en saisie manuelle

Date : 2026-12-10. Statut : accepté. Pas encore implémenté.

## Contexte

L'appli Android sera une messagerie : un chantier est une discussion, et tout ce qu'on y poste (pointage, message, photo, puis pièces, documents, signature) est un événement du journal. De nouveaux types arriveront régulièrement, alors que les téléphones et le nœud ne seront pas mis à jour en même temps. Aujourd'hui `node/src/journal.rs` refuse tout type qu'il ne connaît pas : chaque nouveauté de l'appli exigerait de mettre à jour le nœud d'abord, et un ancien téléphone ne pourrait ni garder ni relayer ce qu'il ne comprend pas.

Pour le MVP, le pointage se fait en saisie manuelle, une fois par jour et par chantier, plutôt qu'avec les sept boutons en direct du cahier des charges (décision de l'utilisateur, 2026-12-10).

## Décision

1. L'enveloppe ne change pas (`v`, `auteur`, `seq`, `prec`, `ts`, `type`, `corps`). `v` versionne l'enveloppe et la chaîne, pas le contenu : ajouter un type ne l'incrémente pas.
2. Un type a un nom définitif `famille.nom`, jamais réutilisé avec un autre sens. Les types existants gardent leur nom.
3. Un type évolue par ajout de champs facultatifs, ignorés par les anciens clients. Un changement incompatible crée un nouveau nom (`pointage.journee.2`).
4. Champs communs aux types du fil d'un chantier : `canal` (obligatoire), `apercu` (texte court de repli écrit par l'auteur), `ref` (facultatif : l'événement corrigé, cité ou visé).
5. Admission en deux étages, identique sur le nœud et sur les téléphones :
   - étage 1, tout événement : signature, chaîne, auteur membre avec un rôle qui écrit, corps objet JSON, taille plafonnée (64 Ko proposés), `canal` existant s'il est présent ;
   - étage 2, types connus : règles métier propres au type.
   Un type inconnu qui passe l'étage 1 est archivé et relayé. Les types d'administration (`entreprise`, `invitation`, `membre`) forment une liste fermée : un type inconnu ne donne jamais de droit. Le calcul des heures et les exports n'utilisent que les types connus.
6. Un client affiche un type inconnu comme une bulle neutre avec son `apercu` et l'invitation à mettre à jour l'appli. Il le garde et le relaie.
7. Les fichiers (photos, documents) ne vont pas dans le journal : l'événement porte le hash, le type MIME et la taille ; le fichier circule à part et se vérifie par son hash.
8. Nouveau type `pointage.journee`, corps : `canal`, `apercu`, `jour` (date locale AAAA-MM-JJ), `depart: {heure, lieu}`, `retour: {heure, lieu}`, `pause_min`, `trajet_aller_min`, `trajet_retour_min`, `note` facultative. Heures en millisecondes, durées en minutes, lieu parmi `atelier` (affiché « Dépôt »), `domicile`, `autre`. Le temps sur site est calculé : (retour − départ) − trajets − pause, jamais saisi. Contrôles : trajets + pause inférieurs à l'amplitude, une saisie par auteur, jour et chantier. Elle se corrige par `correction` (corps remplaçant ou `annule`, avec motif).

## Alternatives écartées

- Refuser les types inconnus (comportement actuel) : sûr, mais impose de mettre à jour le nœud et tous les téléphones avant chaque nouveauté, et perd les événements reçus par un ancien client.
- Un numéro de version de schéma dans le corps : deux mécanismes pour la même chose ; un nouveau nom suffit, et pour un ancien client c'est simplement un type inconnu.
- Garder les sept boutons en direct pour le MVP : plus fidèle au cahier des charges, mais ce n'est pas l'usage voulu au départ. Ils pourront revenir comme un type à part ; le calcul de la semaine additionnera les deux sources.

## Conséquences

- Changement de règle d'admission du nœud (`_ => Err` devient l'étage 1) : à faire avec ses tests, après accord sur le plan d'implémentation.
- Un membre peut pousser un contenu inconnu sans intérêt : le risque est borné par la taille, signé et visible.
- Chaque nouveau type = un schéma décrit dans docs, un validateur dans le cœur Rust partagé, un affichage dans l'appli.
- Le chiffrement par canal prévu au cahier des charges touchera l'enveloppe : il fera l'objet d'un ADR propre et d'un `v` suivant.
