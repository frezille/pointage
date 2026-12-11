# ADR 0005 : un appareil rejoint l'entreprise et reçoit son historique

Date : 2026-12-10. Statut : accepté.

## Contexte

L'appli Android garde son propre journal (`pointage-core`), avec les mêmes règles d'admission que le nœud. Or ces règles n'admettent une genèse que pendant l'adoption du nœud (ADR 0002) : un téléphone qui reçoit l'historique de l'entreprise refuserait son premier événement. Il doit aussi savoir lesquels de ses événements le nœud a déjà reçus.

## Décision

- L'appareil signe son adhésion (`membre`, seq 0) sans l'écrire et l'envoie au nœud, qui la valide contre l'invitation.
- Il déclare alors la genèse attendue : le `e` de l'invitation, hash du premier événement `entreprise`. C'est la seule genèse qu'il admet. Puis il reçoit tout l'historique du nœud, dans l'ordre, avec les règles habituelles ; son adhésion y revient comme les autres événements.
- Ses événements propres sont signés et admis localement d'abord (hors ligne). Une table `confirmes`, en ajout seul, liste ceux que le nœud a acceptés ; les autres sont renvoyés à la synchro suivante.
- La clé `noeud.cle` du dossier est l'identité du pair, nœud ou appareil.

## Alternatives écartées

- Faire confiance au nœud et copier son historique sans vérification : simple, mais un nœud compromis pourrait réécrire l'entreprise sur le téléphone.
- Admettre la première genèse reçue : un faux nœud pourrait faire rejoindre une autre entreprise. L'identifiant de l'invitation l'empêche.

## Conséquences

- Le même code d'admission tourne sur le nœud et sur les téléphones.
- Un appareil qui n'a jamais joint le nœud ne peut pas encore rejoindre : en pair à pair, l'historique viendra d'un autre téléphone, par le même mécanisme.

## Création sur l'appareil

Un appareil peut aussi créer l'entreprise (`creer_entreprise`) : il émet la genèse `entreprise`, qui fait de lui le responsable, comme la PWA. Le nœud est invité plus tard (invitation de rôle `noeud`, code dans `POINTAGE_INVITATION`) et reçoit tout l'historique en un seul envoi, genèse et invitation comprises. Le scan des QR utilise zxing-android-embedded plutôt que ML Kit, qui dépend des services Google Play.
