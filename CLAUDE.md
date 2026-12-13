# CLAUDE.md : Pointage

Ce fichier est la référence du projet. Lis-le en entier avant toute action. Il reste volontairement court : le détail vit dans docs/ et se charge à la demande. Une information non vérifiée est marquée NON VÉRIFIÉ : ne la traite jamais comme un fait.

Protocole de reprise : au début de chaque session et après chaque compaction du contexte, relis ce fichier, puis docs/ETAT.md.

## 1. Objectif

Pointage est une application libre de terrain pour les PME de maintenance : chaque chantier est un canal où l'équipe pointe son temps (trajets, travail, pauses), et plus tard discute et dépose ses preuves. À la clôture, l'appli produit la feuille d'heures et le rapport d'intervention sans ressaisie. Public : PME d'environ 5 techniciens en dépannage chez des clients industriels.

Étape 0 (en cours) : le nœud d'entreprise et le pointage.

    core/         cœur Rust partagé (pointage-core) : format du journal, signatures, admission, SQLite
    ffi/          pont UniFFI (pointage-ffi) : expose core/ à Kotlin (et à Swift)
    android/      appli Android (Kotlin, Compose) : rejoindre, chantiers, fil, saisie, semaine
    node/         nœud d'entreprise (Rust, axum) : sert l'API et la console web, s'appuie sur core/
    web/          console web du nœud (JS sans framework, sans build) : lecture et export, pour les responsables
    tests/        tests JS de la console (Node)
    deploiement/  fichiers génériques de déploiement (entrypoint, Caddy, systemd)
    docs/         décisions, backlog, état d'avancement

Règle d'architecture (ADR 0017, décidée par l'utilisateur le 2026-12-13) : l'affichage est natif de chaque système (Compose sur Android, SwiftUI sur iOS), tout le reste passe dans le cœur Rust (journal, synchro, réseau, lecture des liens et des QR, état dérivé du journal). Le code natif ne garde que les écrans et ce que seul le système fournit : notifications, tâches de fond, caméra, photos, transport HTTP (le cœur décide quoi envoyer, le système porte la requête).

Cible : application Android native et synchronisation pair à pair (Iroh, p2panda ou CRDT, NON VÉRIFIÉ, à trancher par prototype). Le nœud deviendra un pair parmi d'autres.

## 2. Philosophie (ne se négocie pas)

1. Souverain. Les données restent sur les téléphones de l'équipe et sur un nœud qui appartient à l'entreprise. Aucune collecte, aucune transmission vers un tiers.
2. Rien ne s'efface. Chaque événement est signé (Ed25519) et chaîné par auteur. On corrige en ajoutant un événement qui référence l'original, jamais en modifiant. Le journal SQLite refuse UPDATE et DELETE.
3. Les faits, pas la paie. L'appli enregistre ce qui s'est passé. La qualification (trajet domicile, majorations) se fait à l'export, par des règles paramétrables.
4. Hors ligne d'abord. Pointer fonctionne sans réseau ; la synchro se fait dès que le nœud répond.
5. Simple comme une messagerie. Pointer = un bouton, utilisable d'une main, avec des gants.
6. Pas de géolocalisation pour calculer des heures (CE, 15 décembre 2017).

## 3. Priorités, dans l'ordre

1. Confidentialité et sécurité : produit libre, dépôt public à terme (section 6).
2. Intégrité du journal.
3. Zéro entropie : le dépôt est propre à chaque commit.
4. Lisibilité par un humain qui découvre le projet. Le code ennuyeux et explicite gagne toujours.
5. Simplicité d'installation pour une PME sans informaticien (docker compose).

## 4. Format du journal

Un événement est un texte JSON signé tel quel (champ charge) ; son identifiant est le SHA-256 de ce texte. Champs : v, auteur, seq, prec, ts, type, corps. Types et règles d'admission : core/src/journal.rs. Toute évolution du format incrémente v et reste lisible par l'ancien code de vérification (commande verifier).

## 5. Économie de tokens

1. Pour t'orienter : grep, ou un subagent Explore. Ne lis un fichier entier que si nécessaire.
2. Ne lis jamais en entier : Cargo.lock, les CHANGELOG, les sorties de build.
3. Ne colle jamais de gros fichiers ni de sorties de commande complètes dans la conversation. Résume.

## 6. Confidentialité et sécurité (règles de dépôt et de code)

Pointage est un produit libre : tout ce qui est versionné est potentiellement public.

1. Rien de propre à une installation dans le dépôt : pas de domaine, d'IP, de nom d'hôte, de nom de machine, de tunnel, de réseau, de chemin local, de nom d'entreprise réelle, de nom ou d'adresse de personne. Les exemples utilisent exemple.fr, « Mon entreprise », 127.0.0.1.
2. Secrets jamais dans le code ni dans git, même dans un script : clés, jetons, mots de passe, codes d'invitation, fichiers noeud.cle, bases journal.sqlite. Un secret commité est considéré comme compromis : il est changé, puis l'historique est nettoyé avec l'accord de l'utilisateur.
3. Les valeurs propres à une installation vont dans un .env non versionné. Le dépôt ne contient que .env.example, avec des valeurs génériques.
4. Tout matériel réel (exports, captures avec des données, documents clients) va dans private/, jamais versionné.
5. gitleaks passe sur tout l'historique avant chaque push (hook pre-push) et en CI.
6. Réseau : le nœud écoute sur 127.0.0.1 ou sur le réseau interne Docker. L'exposition passe par un proxy ou un tunnel HTTPS choisi par l'installateur, jamais documenté nommément dans le dépôt.
7. Toute route en écriture vérifie signature, chaîne et rôle. Une donnée « au nom de » n'est jamais une preuve d'identité : seule la signature l'est.
8. Erreurs : jamais de détail interne (SQL, chemin) vers le client au-delà d'un message actionnable.
9. Exports CSV : une cellule qui commence par =, +, -, @ est neutralisée.
10. Une faille se signale en privé (SECURITY.md).

## 7. Qualité du code

1. Langue : échanges, commentaires, docs et commits en français. NON TRANCHÉ : les identifiants de l'étape 0 sont en français, alors que les autres projets imposent l'anglais (voir docs/backlog/identifiants-anglais.md). En attendant, garder la cohérence du fichier touché.
2. Commits petits et atomiques, au format Conventional Commits (feat(scope): …, fix, docs, chore, refactor, test). Le hook commit-msg vérifie le format.
3. scripts/check.sh (cargo fmt, clippy, tests Rust, tests JS) passe avant chaque commit ; le hook pre-commit le lance.
4. Un test avec chaque comportement nouveau, en priorité sur l'admission des événements et le calcul des heures.
5. Fonctions courtes, commentaires qui expliquent le pourquoi. Pas de code commenté, pas de TODO sans fichier de backlog.
6. Aucune dépendance ajoutée sans accord explicite de l'utilisateur, avec justification et alternative.
7. Textes sobres dans l'interface : un mot plutôt qu'une phrase.
8. Une décision d'architecture égale un ADR dans docs/decisions, avec l'alternative écartée.

## 8. Règles de travail

1. Avant chaque étape, propose un plan court et attends la validation avant d'écrire du code.
2. Ne dépasse pas le périmètre de l'étape en cours. Toute idée hors périmètre va dans docs/backlog.
3. Signale ce qui n'a pas pu être vérifié, cite la source quand tu t'appuies sur une documentation, vérifie les versions actuelles des bibliothèques avant de les figer.
4. Demande l'accord de l'utilisateur avant : d'ajouter ou changer une dépendance, changer la licence (AGPL-3.0), de modifier le format du journal ou une API, de toucher au réseau ou au déploiement, de contredire un ADR.
5. Après chaque tâche : mets à jour docs/ETAT.md et le CHANGELOG (section « Non publié ») dans le même commit.
6. Un changement visible par l'utilisateur (écran, commande d'installation, de mise à jour ou de sauvegarde) met à jour le README dans la même branche.

## 9. Branches et versions

    main      versions livrables uniquement, taguées vX.Y.Z (jamais de commit direct)
    develop   intégration, toujours verte (jamais de commit de travail direct)
    feat/… fix/… refactor/… test/… chore/… docs/…   une branche par chantier, depuis develop

1. Avant tout travail : `git switch develop && git pull`, puis `git switch -c <type>/<sujet>`.
2. Fusion dans develop en squash quand scripts/check.sh est vert et le CHANGELOG à jour : `git switch develop && git merge --squash <branche> && POINTAGE_INTEGRATION=1 git commit`.
3. Une version est décidée par l'utilisateur : pull request develop → main, tag annoté vX.Y.Z. Le push vers main exige POINTAGE_RELEASE=1.
4. Ne jamais réécrire l'historique de main ou develop sans accord explicite de l'utilisateur.
5. Ne pousse rien sur GitHub sans la demande de l'utilisateur.
6. Activer les hooks après un clone : `git config core.hooksPath .githooks`.
