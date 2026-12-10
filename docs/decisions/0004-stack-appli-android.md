# ADR 0004 : stack de l'appli Android

Date : 2026-12-10. Statut : accepté. Chaque dépendance reste soumise à accord au moment de l'ajouter (CLAUDE.md, 7.6).

## Contexte

La PWA n'est qu'un banc de test. La cible est une appli Android seule (pas d'iOS), hors ligne d'abord, en pair à pair avec le nœud comme pair optionnel. Les règles du journal (format, signatures, admission) existent déjà en Rust dans le nœud et ne doivent pas diverger entre le nœud et les téléphones.

## Décision

- Interface : Kotlin et Jetpack Compose, une seule activité, targetSdk 36 (exigé par Google Play pour les nouvelles applis et mises à jour depuis le 31 août 2026, source : developer.android.com, « Target API level requirements »).
- Cœur : une crate Rust `pointage-core` extraite de `node/src/journal.rs` (format, Ed25519, admission, SQLite en ajout seul), utilisée par le nœud et par l'appli.
- Pont Rust ↔ Kotlin : UniFFI (0.33 publiée le 2026-11-25), bibliothèque compilée pour arm64 et armv7.
- Pair à pair : Iroh 1.0 (2026-06-15, protocole et API stables), appelé depuis le cœur Rust. Le paquet Kotlin officiel ne livre pas de binaire Android : autant l'embarquer dans notre propre bibliothèque.
- Synchro : maison. Les pairs échangent leurs têtes de chaînes (auteur → dernier `seq`), puis les événements manquants. D'abord en HTTP avec le nœud, ensuite sur Iroh.
- Arrière-plan : synchro à l'ouverture, après chaque événement, puis WorkManager périodique.

Ordre : 1. extraire `pointage-core` sans changer le comportement du nœud ; 2. appli Compose qui pointe et synchronise en HTTP ; 3. messages et photos ; 4. Iroh entre téléphones.

## Alternatives écartées

- Flutter avec flutter_rust_bridge : multiplateforme sans objet (Android seul), une couche de plus entre l'écran et Rust.
- Kotlin Multiplatform : même raison.
- Garder la PWA : pas d'Iroh, arrière-plan très limité.
- p2panda (0.6) pour la synchro : son README le dit expérimental, API non stables, aucun binding Android cité. À réévaluer par prototype pour la réplication partielle ou les groupes chiffrés.
- CRDT (Loro, Automerge) : inutile tant qu'aucun contenu n'est modifié à plusieurs ; le journal est déjà une chaîne par auteur.

## NON VÉRIFIÉ

- Compilation d'Iroh 1.0 pour Android arm64 et armv7 dans notre bibliothèque UniFFI, et taille de l'APK qui en résulte.
- Stockage de la clé Ed25519 : support natif par l'Android Keystore ; à défaut, clé chiffrée par une clé AES du Keystore.
- Transfert des photos sur Iroh.
- Limite de 6 h par 24 h des services de premier plan dataSync (Android 15+), reprise du cahier des charges.
- Versions de Kotlin et de Compose : à relever à la création du projet.
