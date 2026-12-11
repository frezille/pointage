# Boîte aux lettres chiffrée

Référence de l'ADR 0006. La boîte relaie des enveloppes qu'elle ne peut pas lire ; les téléphones vérifient tout à la réception.

## Clé, identifiant, jeton

- Clé d'entreprise : 32 octets aléatoires, créés par `creer_entreprise` sur l'appareil, rangés dans la table SQLite `cles(epoque, cle)` (ajout seul, époque 0). Jamais dans le journal d'événements ni sur un serveur. Elle voyage dans le lien d'invitation, dans le fragment (`#...&k=<base64url sans padding>`), que le client HTTP n'envoie jamais.
- Identifiant de boîte = hex(SHA-256("pointage-boite-v1" || clé)).
- Jeton = hex(SHA-256("pointage-jeton-v1" || clé)), en-tête `x-pointage-jeton`. La boîte ne stocke que le SHA-256 du jeton : le premier dépôt le fixe, les suivants (et toute lecture) doivent le présenter. Comparaison en temps constant.

## Enveloppe

`version(1)=1 | époque(4, grand-boutiste) | nonce(24) | chiffré` ; XChaCha20-Poly1305, données associées = identifiant de boîte (ASCII). Le clair est le JSON `{"charge":"...","sig":"..."}` de l'événement signé, format inchangé.

## Routes (`serve --boite`)

- `POST /boite/{id}` : corps brut (enveloppe, 6 Mo au plus). Réponse `{"rang": N}`.
- `GET /boite/{id}?depuis=N` : `{"enveloppes":[{"rang":N,"enveloppe":"<hex>"}]}`, 500 au plus (et environ 8 Mo) par réponse, par rang croissant. Une boîte inconnue donne une liste vide.
- `PUT /boite/{id}/fichiers/{nom}` : corps brut (enveloppe d'un fichier, 5 Mo + 1 Ko au plus), même jeton. Idempotent (un nom déjà présent n'est ni réécrit ni recompté). `{"ok":true}`.
- `GET /boite/{id}/fichiers/{nom}` : l'enveloppe brute, ou 404 tant que le fichier n'est pas déposé (le téléphone réessaie plus tard).
- `nom` : 64 hexadécimaux minuscules, validés avant tout accès au stockage.
- Erreurs : 400 (identifiant ou enveloppe invalide), 401 (jeton manquant ou refusé), 500. Message sobre `{"erreur":"..."}`.
- `id` : 64 caractères hexadécimaux minuscules.
- Stockage : `<donnees>/boite.sqlite` (tables `enveloppes` et `fichiers`, comptées ensemble dans le plafond POINTAGE_BOITE_MAX_MO, refus 507), en ajout seul (triggers contre UPDATE et DELETE). Ni journal, ni `noeud.cle`.

## Fichiers (photos)

- Nom dans la boîte = hex(SHA-256("pointage-fichier-v1" || clé || hash_clair)) : sans la clé, le serveur ne relie pas le fichier à son empreinte en clair.
- Enveloppe de même format que les événements ; le clair est le fichier brut ; données associées = identifiant de boîte || hash_clair (ASCII).
- À l'ouverture, SHA-256(clair) doit valoir hash_clair, sinon refus.
- L'appareil dépose ses photos avant les enveloppes d'événements (liste `photos_boite`, distincte de celle du nœud) et télécharge après réception celles qui manquent.

## Côté appareil

`a_deposer` (événements locaux absents de la table `deposes`), `marquer_depose`, `recevoir_enveloppe` (ouvre, puis admission normale : signature, chaîne, rôle). Une enveloppe qui s'ouvre mais n'est pas admissible (elle devance son prédécesseur ou son canal) est rangée dans la table `en_attente` (ajout seul ; en attente = absente du journal) et réessayée après chaque réception réussie et chaque lot, tant qu'une passe ; une enveloppe qui ne s'ouvre pas est seulement comptée ; l'onglet Équipe affiche « N en attente ». ce qui vient de la boîte est marqué déposé. Limites connues : pas de quota par boîte ; la rotation de clé (époque suivante) n'est pas encore implémentée.
