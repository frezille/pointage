# Pointage — étape 0

Nœud d'entreprise + application de pointage (PWA Android), première brique de l'appli terrain maintenance décrite dans le cahier des charges.

## Ce que fait l'étape 0

- **Nœud d'entreprise** (`node/`, Rust) : il porte l'entité entreprise (nom, clé du nœud, membres et rôles) et le journal. Le journal est en ajout seul et contient des événements signés Ed25519, chaînés par auteur. Le nœud vérifie chaque signature et chaque chaîne, ajoute sa propre heure de réception et refuse toute modification (c'est aussi verrouillé par des triggers SQLite). La commande `verifier` revérifie tout le journal.
- **PWA** (`web/`) : elle s'installe depuis Chrome sur Android avec « Ajouter à l'écran d'accueil ». La clé de signature est créée sur le téléphone et n'en sort pas. On peut pointer hors ligne : les événements sont signés, mis en file, puis envoyés dès que le nœud répond.
  - Les 7 pointages (départ avec son point de départ, arrivée sur site, pauses, fin de travail, départ du site avec sa destination, arrivée), avec le bouton suivant logique en avant.
  - L'enchaînement de chantiers : le trajet entre deux chantiers est rattaché au chantier d'arrivée.
  - Les corrections, qui référencent l'original avec un motif, et les oublis déclarés après coup, avec leur heure de saisie. Tout reste visible.
  - Une vue semaine par jour et par chantier, avec les trajets qualifiés (atelier/inter-chantiers et domicile), les anomalies et les écarts d'horloge.
  - L'export CSV (le sien, ou toute l'équipe pour le responsable).
  - Les chantiers : création, clôture et réouverture, réservées au responsable.

Pas encore fait : photos et documents, invitation par QR, récap hebdo signé et contresigné, rapport PDF, synchro pair à pair (Iroh) et rappel par notification quand l'appli est fermée. Pour l'instant, le rappel de pointage ouvert s'affiche seulement à l'ouverture de l'appli.

## Format d'un événement

```json
{"v":1,"auteur":"<clé pub hex>","seq":12,"prec":"<sha256 de l'événement précédent de l'auteur>",
 "ts":1796925343912,"type":"pointage","corps":{"evenement":"depart","lieu":"atelier","canal":"<hash>"}}
```

Le texte JSON est signé tel quel (champ `charge`), et son hash SHA-256 sert d'identifiant. Il n'y a pas de canonicalisation à gérer. Types : `entreprise`, `membre` (émis par le nœud seulement), `canal.creation`, `canal.cloture`, `canal.reouverture`, `pointage`, `correction`, `oubli`.

## Déploiement sur la VM du NAS (Docker / Portainer)

Il faut Docker et Compose sur la VM, ainsi qu'un tunnel (Cloudflare Tunnel ou équivalent) qui expose un sous-domaine en HTTPS. Le HTTPS est obligatoire pour que la PWA garde sa clé et fonctionne hors ligne.

```sh
git clone https://github.com/ProtoGulix/pointage && cd pointage
# Éditer docker-compose.yml : ENTREPRISE (nom), et le réseau du tunnel si besoin
docker compose up -d --build
```

Le nœud écoute sur le port 8080 du conteneur. Fais pointer le tunnel vers `http://<ip-de-la-vm>:8080`, ou vers `http://pointage:8080` si le tunnel tourne en conteneur sur le même réseau Docker (voir les commentaires du compose). La stack apparaît ensuite dans Portainer.

Pour ton invitation de responsable :

```sh
docker exec pointage pointage-noeud --donnees /donnees invite --role responsable --url https://pointage.ton-domaine.fr
```

Ouvre le lien dans Chrome sur le téléphone, saisis ton prénom, puis « Ajouter à l'écran d'accueil ». Pour inviter un technicien, c'est la même commande avec `--role technicien` (le code est à usage unique et valable 72 h par défaut).

**Mise à jour** : `git pull && docker compose up -d --build`. Le volume `pointage-donnees` est conservé.

**Sauvegarde** : `docker exec pointage pointage-noeud --donnees /donnees sauvegarde --vers /donnees/sauvegardes` fait une copie cohérente à chaud du journal et de la clé du nœud. Copie ensuite ce dossier hors du NAS, chiffré. Sans `noeud.cle`, le journal reste vérifiable, mais le nœud ne peut plus signer d'adhésions.

**Vérification d'intégrité** : `docker exec pointage pointage-noeud --donnees /donnees verifier`.

### Variante VPS sans Docker

`deploiement/Caddyfile` et `deploiement/pointage-noeud.service` servent au cas d'un VPS avec Caddy et systemd : `cargo build --release` dans `node/`, puis lancer le binaire avec `--donnees /var/lib/pointage serve --web ./web`.

## Développement

```sh
cd node && cargo run -- --donnees ../donnees init --entreprise "Test"
cargo run -- --donnees ../donnees invite --role responsable --url http://localhost:8080
cargo run -- --donnees ../donnees serve --web ../web     # http://localhost:8080
node tests/heures.test.mjs                               # calcul des heures
```

`localhost` compte comme contexte sécurisé. Ailleurs, la PWA a besoin de HTTPS pour la clé et le hors ligne.
