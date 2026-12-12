# Pointage — étape 0

Nœud d'entreprise + application de pointage (PWA Android), première brique de l'appli terrain maintenance décrite dans le cahier des charges.

## Ce que fait l'étape 0

- **Nœud d'entreprise** (`node/`, Rust) : il porte l'entité entreprise (nom, clé du nœud, membres et rôles) et le journal. Le journal est en ajout seul et contient des événements signés Ed25519, chaînés par auteur. Le nœud vérifie chaque signature et chaque chaîne, ajoute sa propre heure de réception et refuse toute modification (c'est aussi verrouillé par des triggers SQLite). La commande `verifier` revérifie tout le journal.
- **PWA** (`web/`) : elle s'installe depuis Chrome sur Android avec « Ajouter à l'écran d'accueil ». La clé de signature est créée sur le téléphone et n'en sort pas. On peut pointer hors ligne : les événements sont signés, mis en file, puis envoyés dès que le nœud répond.
  - La saisie d'une journée : départ et retour (dépôt, domicile ou autre chantier), trajets et pause ; le temps sur site est calculé. Corriger ou annuler depuis « Journal ».
  - Les 7 pointages (départ avec son point de départ, arrivée sur site, pauses, fin de travail, départ du site avec sa destination, arrivée), avec le bouton suivant logique en avant.
  - L'enchaînement de chantiers : le trajet entre deux chantiers est rattaché au chantier d'arrivée.
  - Les corrections, qui référencent l'original avec un motif, et les oublis déclarés après coup, avec leur heure de saisie. Tout reste visible.
  - Une vue semaine par jour et par chantier, avec les trajets qualifiés (atelier/inter-chantiers et domicile), les anomalies et les écarts d'horloge.
  - L'export CSV (le sien, ou toute l'équipe pour le responsable).
  - Les chantiers : création, clôture et réouverture, réservées au responsable.

Pas encore fait : photos et documents, invitation par QR, récap hebdo signé et contresigné, rapport PDF, synchro pair à pair (Iroh) et rappel par notification quand l'appli est fermée. Pour l'instant, le rappel de pointage ouvert s'affiche seulement à l'ouverture de l'appli.

## Format d'un événement

```json
{"v":2,"auteur":"<clé pub hex>","seq":12,"prec":"<sha256 de l'événement précédent de l'auteur>",
 "ts":1796925343912,"type":"pointage","corps":{"evenement":"depart","lieu":"atelier","canal":"<hash>"}}
```

Le texte JSON est signé tel quel (champ `charge`), et son hash SHA-256 sert d'identifiant. Il n'y a pas de canonicalisation à gérer. Les types et leurs règles sont décrits dans [docs/types.md](docs/types.md). Un type inconnu d'un ancien client est gardé et relayé, jamais refusé pour cette seule raison (ADR 0003).

## Déploiement Docker

Il faut Docker et Compose sur la machine, et un proxy ou un tunnel qui expose le nœud en HTTPS. La PWA a besoin du HTTPS pour garder sa clé et fonctionner hors ligne.

```sh
git clone <url-du-depot> pointage && cd pointage
cp .env.example .env      # puis adapter : port, réseau éventuel
docker compose up -d --build
```

Tous les réglages d'installation sont dans `.env`, qui n'est jamais versionné.

- `POINTAGE_INVITATION` : le code de l'invitation « nœud » créée dans l'appli (voir « Premier démarrage »). Inutile une fois le nœud rattaché.
- `POINTAGE_ADRESSE` et `POINTAGE_PORT` : où le nœud est publié sur l'hôte (`127.0.0.1:8080` par défaut). Change le port s'il est déjà pris.
- `COMPOSE_FILE` et `POINTAGE_RESEAU` (optionnels) : rattachent le nœud au réseau Docker d'un tunnel ou d'un proxy en conteneur, qui le joint alors sur `http://pointage:8080`.

**HTTPS obligatoire.** Sur une adresse en `http://` autre que `localhost` (une IP du réseau local par exemple), Chrome bloque la clé de signature et l'adhésion est impossible. Il faut passer par le proxy ou le tunnel HTTPS. La clé est liée à l'adresse de l'appli : un téléphone qui change d'adresse doit être invité de nouveau. Il vaut donc mieux fixer l'adresse définitive avant d'inviter.

**Premier démarrage.** Le nœud est un pair muet : il archive et relaie, mais ne crée pas l'entreprise (voir [l'ADR 0002](docs/decisions/0002-noeud-pair-muet.md)).

1. Ouvre l'appli dans Chrome et choisis « Créer l'entreprise » : nom de l'entreprise et prénom. Ton appareil en devient le premier responsable.
2. Dans l'appli, ouvre l'engrenage (Paramètres), section « Synchronisation », et choisis « Inviter le nœud ». L'appli affiche un code.
3. Mets ce code dans `.env` (`POINTAGE_INVITATION=…`), puis `docker compose up -d`. À la synchro suivante, le nœud reçoit l'entreprise et la rejoint. `docker logs pointage` le confirme (« nœud rattaché »).

**Inviter.** Dans l'onglet « Équipe », le responsable touche « Inviter » : une feuille affiche aussitôt le QR, le code et « Partager le lien ». L'invité arrive technicien ; le responsable change son rôle en touchant son nom dans l'équipe. Les invitations en cours restent listées, et toucher l'une d'elles créée sur ce téléphone réaffiche son QR. L'autre appareil scanne le QR (avec l'appareil photo, ou avec « Scanner un QR » dans « Rejoindre »), ou bien saisit le code. Chaque code est à usage unique et valable 72 h. Le format du lien est décrit dans [l'ADR 0001](docs/decisions/0001-format-invitation.md).

Une fois l'appareil inscrit, « Ajouter à l'écran d'accueil » installe l'appli.

**Mise à jour** : `git pull && docker compose up -d --build && docker image prune -f`. Le volume `pointage-donnees` est conservé ; `docker image prune -f` supprime l'image précédente, devenue inutile. La compilation réutilise ses caches d'un build à l'autre sans les dupliquer ; pour en plafonner la taille : `docker builder prune -f --max-used-space 5GB`. Les applis ouvertes se rechargent d'elles-mêmes à la synchro suivante (une minute au plus), sauf pendant une saisie.

**Sauvegarde** : `docker exec pointage pointage-noeud --donnees /donnees sauvegarde --vers /donnees/sauvegardes` fait une copie cohérente à chaud du journal et de la clé du nœud. Copie-la ensuite hors de la machine, chiffrée. Sans `noeud.cle`, le journal reste vérifiable, mais le nœud perd son identité de membre et doit être invité de nouveau.

**Vérification d'intégrité** : `docker exec pointage pointage-noeud --donnees /donnees verifier`.

**Diagnostic** : `docker logs pointage` montre une ligne par appel d'API (méthode, chemin, statut, durée) et la raison de chaque adhésion, envoi ou lecture refusés. Les logs sont anonymes : ni nom, ni code d'invitation, ni adresse IP, ni contenu de pointage. Un appareil n'y apparaît que par les 8 premiers caractères de sa clé.

**Appareil inconnu du nœud** (nœud réinitialisé, ou téléphone inscrit ailleurs) : l'appli affiche « Appareil inconnu de ce nœud » avec un bouton « Réinitialiser ». Il efface les données de l'appli sur le téléphone, y compris les pointages non envoyés, puis rouvre l'adhésion. Ouvrir d'abord le lien d'invitation permet d'avoir le code prérempli.

**Proxy d'authentification devant le nœud** : quand sa session expire, l'appli affiche « Session expirée : recharge la page ». Le pointage continue hors ligne en attendant.

### Boîte aux lettres (sans nœud)

`pointage-noeud --donnees /donnees serve --boite --adresse 127.0.0.1:8080` lance seulement la boîte aux lettres : elle stocke des enveloppes chiffrées (`/donnees/boite.sqlite`) qu'elle ne peut pas lire, sans journal ni clé de nœud. Comme le nœud, elle s'expose derrière un proxy ou un tunnel HTTPS choisi par l'installateur, et l'appli y accède par une adresse du type `https://exemple.fr`. Dans l'appli : engrenage (Paramètres), « Boîte aux lettres ». Le lien d'invitation porte la clé de l'entreprise dans son fragment (`#`), qui n'est jamais envoyé au serveur. Format et routes : `docs/boite.md`.

Notifications : rien à installer. Par défaut, l'appli garde une connexion ouverte avec la boîte (service Android « Pointage : à l'écoute », sans Google ni appli tierce) et notifie dès qu'un dépôt arrive ; Paramètres affiche le mode (« Directes ») et un interrupteur « En arrière-plan ». Option : si un distributeur UnifiedPush est déjà installé sur le téléphone, l'appli l'utilise seule (mode « UnifiedPush »). Dans ce cas la boîte crée sa clé VAPID au premier démarrage (`vapid.cle` dans le dossier des données, à sauvegarder comme un secret) et envoie des réveils vides et chiffrés ; elle doit pouvoir joindre le serveur du distributeur en HTTPS. `POINTAGE_VAPID_SUB` fixe le contact transmis (`mailto:admin@exemple.fr` par défaut). Derrière un proxy, la requête d'attente dure jusqu'à 50 s : le délai de lecture du proxy doit dépasser 60 s.

### Variante VPS sans Docker

`deploiement/Caddyfile` et `deploiement/pointage-noeud.service` servent au cas d'un VPS avec Caddy et systemd : `cargo build --release -p pointage-noeud` à la racine du dépôt, puis lancer `target/release/pointage-noeud` avec `--donnees /var/lib/pointage serve --web ./web`.

## Développement

```sh
cd node && cargo run -- --donnees ../donnees serve --web ../web     # http://localhost:8080
# créer l'entreprise dans l'appli, inviter « Le nœud », puis relancer avec le code :
POINTAGE_INVITATION=XXXX-XXXX-XXXX cargo run -- --donnees ../donnees serve --web ../web
node tests/heures.test.mjs                               # calcul des heures
```

`localhost` compte comme contexte sécurisé. Ailleurs, la PWA a besoin de HTTPS pour la clé et le hors ligne.

## Appli Android (en cours, debug seulement)

Prérequis : SDK Android (plateforme 37, NDK 30.0.16248370), Rust avec les cibles `aarch64-linux-android` et `armv7-linux-androideabi`, `cargo-ndk`, JDK 17 ou plus.

```sh
echo "sdk.dir=$HOME/Android/Sdk" > android/local.properties
cd android && ./gradlew assembleDebug        # compile aussi le cœur Rust (cargo-ndk) et les liaisons UniFFI
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Téléphone en mode développeur (débogage USB ou Wi-Fi). Pour rejoindre : créer une invitation (onglet Équipe de la PWA ou de l'appli), coller le lien ou le code dans l'appli. L'appli native ne passe pas un proxy d'authentification : en debug, donner l'adresse locale du nœud (HTTP autorisé en debug seulement).

## Contribuer

Les règles du projet sont dans [CLAUDE.md](CLAUDE.md) : branches `develop` et `feat/…`, Conventional Commits, `scripts/check.sh` avant chaque commit, et aucun réglage propre à une installation dans le dépôt. Pour activer les hooks : `git config core.hooksPath .githooks` (il faut aussi [gitleaks](https://github.com/gitleaks/gitleaks)).

## Licence

AGPL-3.0 : voir [LICENSE](LICENSE).
