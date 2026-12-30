# Pointage — étape 0

Nœud d'entreprise, appli Android de pointage et console web du nœud, première brique de l'appli terrain maintenance décrite dans le cahier des charges.

## Ce que fait l'étape 0

- **Nœud d'entreprise** (`node/`, Rust) : il porte l'entité entreprise (nom, clé du nœud, membres et rôles) et le journal. Le journal est en ajout seul et contient des événements signés Ed25519, chaînés par auteur. Le nœud vérifie chaque signature et chaque chaîne, ajoute sa propre heure de réception et refuse toute modification (c'est aussi verrouillé par des triggers SQLite). La commande `verifier` revérifie tout le journal.
- **Appli Android** (`android/`) : la clé de signature est créée sur le téléphone et n'en sort pas. On pointe hors ligne (journée : départ, retour, trajets, pause), on écrit et on dépose des photos dans le fil de chaque chantier ; tout part dès que le nœud ou la boîte aux lettres répond. Onglet Clients (ADR 0022) : les clients, leurs machines (les étiquettes d'équipement de leurs chantiers) et, pour chaque machine, l'historique de ses interventions, calculés d'après les chantiers. Le bouton formulaire de la barre du fil ouvre le « Rapport d'intervention » (type, compteur, contrôles, travaux, pièces, remise en route) : il est décrit en données dans le cœur et se poste comme une carte dans le fil, rattachée à une machine du chantier ([ADR 0022](docs/decisions/0022-clients-machines-et-formulaires.md)). Onglet Semaine, l'icône de partage exporte mes heures (semaine affichée, mois en cours ou précédent) en PDF ou en CSV (même format que la console) vers l'appli choisie ; rien ne part sans ce geste. Une journée n'est marquée « corrigée » que si la correction vient d'un autre auteur (un responsable) : le technicien qui rectifie son propre pointage n'est pas signalé. Toucher un pointage dans le fil ouvre une feuille : corriger (saisie pré-remplie) ou annuler la journée avec un motif ; l'original reste dans le journal. Sans chantier encore défini, « Pointer » propose « Sans chantier » : la journée est un brouillon, comptée dans la semaine et marquée « À rattacher » ; on la rattache ensuite à un chantier depuis Ma semaine. Un chantier porte plusieurs équipements, saisis en étiquettes : l'appli propose ceux déjà connus chez le client, un nom nouveau devient une étiquette sans autre étape ; le bouton Infos (ⓘ) du fil en ajoute en cours de chantier, corrige le motif (et le client, pour un responsable) et porte Clôturer.
- **Console web du nœud** (`web/`, [ADR 0009](docs/decisions/0009-console-web-du-noeud.md)) : servie par le nœud, pour les responsables, sur un ordinateur. Lecture et export seulement : heures de l'équipe par semaine ou par mois avec export CSV, fils des chantiers avec rapport d'intervention à imprimer, équipe, état du nœud. Pour l'ouvrir, aller sur l'adresse du nœud, puis dans l'appli : engrenage (Paramètres), « Scanner le code du nœud », et scanner le QR affiché. Le navigateur ne garde aucune clé, seulement un cookie de session de 12 h. Rien ne s'écrit depuis la console : tout acte reste signé sur un téléphone.

Pas encore fait : récap hebdo signé et contresigné, synchro pair à pair (Iroh).

## Format d'un événement

```json
{"v":2,"auteur":"<clé pub hex>","seq":12,"prec":"<sha256 de l'événement précédent de l'auteur>",
 "ts":1796925343912,"type":"pointage","corps":{"evenement":"depart","lieu":"atelier","canal":"<hash>"}}
```

Le texte JSON est signé tel quel (champ `charge`), et son hash SHA-256 sert d'identifiant. Il n'y a pas de canonicalisation à gérer. Les types et leurs règles sont décrits dans [docs/types.md](docs/types.md). Un type inconnu d'un ancien client est gardé et relayé, jamais refusé pour cette seule raison (ADR 0003).

## Déploiement Docker

Il faut Docker et Compose sur la machine, et un proxy ou un tunnel qui expose le nœud en HTTPS. La console a besoin du HTTPS pour son cookie de session.

```sh
git clone <url-du-depot> pointage && cd pointage
cp .env.example .env      # puis adapter : port, réseau éventuel
docker compose up -d --build
```

Tous les réglages d'installation sont dans `.env`, qui n'est jamais versionné.

- `POINTAGE_INVITATION` (facultatif) : le code d'une invitation « nœud » créée dans l'appli, si tu ne rattaches pas le nœud par QR (voir « Premier démarrage »). Inutile une fois le nœud rattaché.
- `POINTAGE_ADRESSE` et `POINTAGE_PORT` : où le nœud est publié sur l'hôte (`127.0.0.1:8080` par défaut). Change le port s'il est déjà pris.
- `POINTAGE_METRIQUES_ADRESSE` (facultatif) : adresse où servir les métriques Prometheus (`GET /metrics`), par exemple `0.0.0.0:9100` pour un Prometheus sur le réseau interne Docker. Seulement des totaux : requêtes par route et par classe de statut, durées, stockage de la boîte, réveils, purge. Rien par boîte ni par adresse. Ne le publie jamais derrière ton tunnel.
- `POINTAGE_ENTETE_IP` (facultatif) : l'en-tête où ton proxy ou ton tunnel met l'adresse du client. La limite de débit (300 requêtes par minute) compte alors par adresse, et non plus par appareil. Ne le règle que si ton proxy écrase cet en-tête.
- `COMPOSE_FILE` et `POINTAGE_RESEAU` (optionnels) : rattachent le nœud au réseau Docker d'un tunnel ou d'un proxy en conteneur, qui le joint alors sur `http://pointage:8080`.

**HTTPS obligatoire pour la console.** Sur une adresse en `http://` autre que `localhost`, le navigateur refuse le cookie de session : la connexion par QR aboutit côté téléphone mais la console reste sur l'écran du QR. Il faut passer par le proxy ou le tunnel HTTPS.

**Premier démarrage.** Le nœud est un pair muet : il archive et relaie, mais ne crée pas l'entreprise (voir [l'ADR 0002](docs/decisions/0002-noeud-pair-muet.md)).

1. Dans l'appli Android, choisis « Créer l'entreprise » : nom de l'entreprise et prénom. Ton téléphone en devient le premier responsable.
2. Démarre le nœud (`docker compose up -d`) et ouvre sa page en HTTPS dans les 10 minutes. Tant qu'il est vierge, elle affiche « Rattacher ce nœud » et demande le code de 6 caractères que `docker logs pointage` montre (« code de rattachement … »), puis un QR ([ADR 0010](docs/decisions/0010-rattachement-du-noeud-par-qr.md)). Cinq codes faux ferment la fenêtre : redémarre le nœud.
3. Dans l'appli : engrenage (Paramètres), « Scanner le code du nœud ». Vérifie l'adresse affichée, puis « Rattacher ». Le téléphone crée l'invitation du nœud, lui remet tout le journal de l'entreprise et règle son adresse. La page passe d'elle-même à l'écran de connexion de la console.

Le scan n'est accepté que si l'entreprise n'a pas encore de nœud : pour en remplacer un, restaure sa sauvegarde, ou passe par l'invitation dans `.env` ci-dessous. Passé 10 minutes, le QR ne fonctionne plus : redémarre le nœud pour rouvrir la fenêtre. Autre voie, sans fenêtre : dans l'appli, « Inviter le nœud » affiche un code ; mets-le dans `.env` (`POINTAGE_INVITATION=…`) puis `docker compose up -d`. `docker logs pointage` confirme le rattachement (« nœud rattaché »).

**Inviter.** Dans l'onglet « Équipe », le responsable touche « Inviter » : une feuille affiche aussitôt le QR, le code et « Partager le lien ». L'invité arrive technicien ; le responsable change son rôle en touchant son nom dans l'équipe, ou le retire de l'équipe (téléphone perdu, départ) : il ne lit ni n'envoie plus rien, ses heures passées restent ([ADR 0013](docs/decisions/0013-exclusion-d-un-membre.md)). Le nœud se retire de la même façon. Après un retrait ou une invitation annulée, expirée ou utilisée, l'appli change toute seule la clé de la boîte aux lettres ([ADR 0014](docs/decisions/0014-rotation-de-la-cle-de-boite.md)). Les invitations en cours restent listées, et toucher l'une d'elles créée sur ce téléphone réaffiche son QR. L'autre appareil scanne le QR (avec l'appareil photo, ou avec « Scanner un QR » dans « Rejoindre »), ou bien saisit le code. Chaque code est à usage unique et valable 72 h. Le format du lien est décrit dans [l'ADR 0001](docs/decisions/0001-format-invitation.md).

**Mise à jour** : `git pull && docker compose up -d --build && docker image prune -f`. Le volume `pointage-donnees` est conservé ; `docker image prune -f` supprime l'image précédente, devenue inutile. La compilation réutilise ses caches d'un build à l'autre sans les dupliquer ; pour en plafonner la taille : `docker builder prune -f --max-used-space 5GB`. La mise à jour redémarre le nœud : les sessions de la console sont fermées, il faut rescanner le QR.

**Sauvegarde** : `docker exec pointage pointage-noeud --donnees /donnees sauvegarde --vers /donnees/sauvegardes` fait une copie cohérente à chaud du journal et de la clé du nœud. Copie-la ensuite hors de la machine, chiffrée. Sans `noeud.cle`, le journal reste vérifiable, mais le nœud perd son identité de membre et doit être invité de nouveau.

**Vérification d'intégrité** : `docker exec pointage pointage-noeud --donnees /donnees verifier`.

**Diagnostic** : `docker logs pointage` montre une ligne par appel d'API (méthode, chemin, statut, durée) et la raison de chaque adhésion, envoi ou lecture refusés. Les logs sont anonymes : ni nom, ni code d'invitation, ni adresse IP, ni contenu de pointage. Un appareil n'y apparaît que par les 8 premiers caractères de sa clé.

**Chantiers clôturés** : un nouvel appareil ne charge pas d'office les messages et les photos des chantiers clôturés ([ADR 0012](docs/decisions/0012-messages-des-chantiers-clotures-a-la-demande.md)). Ils arrivent à l'ouverture du fil, ou en fond sur un réseau Wi-Fi. Les pointages arrivent toujours en entier : les heures sont justes dès l'inscription.

**Console** : avant d'ouvrir, le téléphone montre quel navigateur a demandé la connexion, et depuis quand (avec son adresse si `POINTAGE_ENTETE_IP` est réglé). N'ouvre que si c'est l'ordinateur devant toi. Une session dure 12 h et vit en mémoire du nœud (un redémarrage déconnecte tout le monde). L'écran « Nœud » de la console liste les sessions ouvertes et permet d'en fermer une. Un membre qui perd le rôle de responsable perd aussitôt sa session.

### Boîte aux lettres (sans nœud)

`pointage-noeud --donnees /donnees serve --boite --adresse 127.0.0.1:8080` lance seulement la boîte aux lettres : elle stocke des enveloppes chiffrées (`/donnees/boite.sqlite`) qu'elle ne peut pas lire, sans journal ni clé de nœud. Comme le nœud, elle s'expose derrière un proxy ou un tunnel HTTPS choisi par l'installateur, et l'appli y accède par une adresse du type `https://exemple.fr`. Dans l'appli : engrenage (Paramètres), « Boîte aux lettres ». Le lien d'invitation porte la clé de l'entreprise dans son fragment (`#`), qui n'est jamais envoyé au serveur. Format et routes : `docs/boite.md`.

Notifications : rien à installer. Par défaut, l'appli garde une connexion ouverte avec la boîte (service Android « Pointage : à l'écoute », sans Google ni appli tierce) et notifie dès qu'un dépôt arrive ; Paramètres affiche le mode (« Directes ») et un interrupteur « En arrière-plan ». Option : si un distributeur UnifiedPush est déjà installé sur le téléphone, l'appli l'utilise seule (mode « UnifiedPush »). Dans ce cas la boîte crée sa clé VAPID au premier démarrage (`vapid.cle` dans le dossier des données, à sauvegarder comme un secret) et envoie des réveils vides et chiffrés ; elle doit pouvoir joindre le serveur du distributeur en HTTPS. Réglages de la boîte : `POINTAGE_BOITE_MAX_MO` (plafond total, 1024 Mo), `POINTAGE_BOITE_QUOTA_MO` (quota d'une boîte, le plafond par défaut) et `POINTAGE_BOITE_MAX` (nombre de boîtes, 10 par défaut ; une boîte existante n'est jamais refusée). `POINTAGE_BOITE_FICHIERS_JOURS` (durée de vie des photos dans la boîte, 30 jours par défaut, 0 = jamais ; les messages et pointages restent). `POINTAGE_VAPID_SUB` fixe le contact transmis (`mailto:admin@exemple.fr` par défaut). Derrière un proxy, la requête d'attente dure jusqu'à 50 s : le délai de lecture du proxy doit dépasser 60 s.

### Variante VPS sans Docker

`deploiement/Caddyfile` et `deploiement/pointage-noeud.service` servent au cas d'un VPS avec Caddy et systemd : `cargo build --release -p pointage-noeud` à la racine du dépôt, puis lancer `target/release/pointage-noeud` avec `--donnees /var/lib/pointage serve --web ./web`.

## Développement

```sh
cd node && cargo run -- --donnees ../donnees serve --web ../web     # http://localhost:8080
# créer l'entreprise dans l'appli Android, inviter le nœud, puis relancer avec le code :
POINTAGE_INVITATION=XXXX-XXXX-XXXX cargo run -- --donnees ../donnees serve --web ../web
node tests/outils.test.mjs                               # export CSV et périodes de la console
```

`localhost` compte comme contexte sécurisé : la console y fonctionne en HTTP.

## Appli Android (en cours, debug seulement)

Prérequis : SDK Android (plateforme 37, NDK 30.0.16248370), Rust avec les cibles `aarch64-linux-android` et `armv7-linux-androideabi`, `cargo-ndk`, JDK 17 ou plus.

```sh
echo "sdk.dir=$HOME/Android/Sdk" > android/local.properties
cd android && ./gradlew assembleDebug        # compile aussi le cœur Rust (cargo-ndk) et les liaisons UniFFI
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Téléphone en mode développeur (débogage USB ou Wi-Fi). Pour rejoindre : créer une invitation (onglet Équipe de l'appli), coller le lien ou le code dans l'appli. L'appli native ne passe pas un proxy d'authentification : en debug, donner l'adresse locale du nœud (HTTP autorisé en debug seulement).

## Contribuer

Les règles du projet sont dans [CLAUDE.md](CLAUDE.md) : branches `develop` et `feat/…`, Conventional Commits, `scripts/check.sh` avant chaque commit, et aucun réglage propre à une installation dans le dépôt. Pour activer les hooks : `git config core.hooksPath .githooks` (il faut aussi [gitleaks](https://github.com/gitleaks/gitleaks)).

## Licence

AGPL-3.0 : voir [LICENSE](LICENSE).
