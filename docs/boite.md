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
- `GET /boite/{id}/attendre?depuis=N` (jeton requis) : `{"rang": N}`. Si le dernier rang de la boîte dépasse `depuis`, réponse immédiate ; sinon la requête reste ouverte jusqu'au prochain dépôt dans cette boîte ou 50 s, puis rend le rang courant (inchangé si le délai est écoulé). Au plus 200 attentes simultanées au total (429 au-delà). État en mémoire par boîte (`Notify`), retiré quand plus personne n'attend. C'est le mode de notification par défaut de l'appli (service de premier plan) ; les réveils UnifiedPush ci-dessous sont une option.
- `PUT /boite/{id}/fichiers/{nom}` : corps brut (enveloppe d'un fichier, 5 Mo + 1 Ko au plus), même jeton. Idempotent (un nom déjà présent n'est ni réécrit ni recompté). `{"ok":true}`.
- `GET /boite/{id}/fichiers/{nom}` : l'enveloppe brute, 404 tant que le fichier n'est pas déposé (le téléphone réessaie plus tard), 410 s'il a été purgé (ADR 0015 : le téléphone ne le redemande plus à la boîte).
- `nom` : 64 hexadécimaux minuscules, validés avant tout accès au stockage.
- Erreurs : 400 (identifiant ou enveloppe invalide), 401 (jeton manquant ou refusé), 500. Message sobre `{"erreur":"..."}`.
- `id` : 64 caractères hexadécimaux minuscules.
- Stockage : `<donnees>/boite.sqlite` (tables `enveloppes` et `fichiers`, comptées ensemble dans le plafond POINTAGE_BOITE_MAX_MO, dans le quota de chaque boîte POINTAGE_BOITE_QUOTA_MO, refus 507 ; au-delà de POINTAGE_BOITE_MAX boîtes, un dépôt qui en créerait une nouvelle est refusé en 507, « trop de boîtes sur ce serveur »), en ajout seul (triggers contre UPDATE et DELETE). Ni journal, ni `noeud.cle`.

## Durée de vie des fichiers (ADR 0015)

- Les fichiers expirent POINTAGE_BOITE_FICHIERS_JOURS jours (30 par défaut, 0 = jamais) après leur dépôt (`fichiers.depose_le`). Purge au démarrage puis toutes les heures ; les noms purgés vont dans `fichiers_expires` (ajout seul). Un nouveau dépôt du même nom est accepté et repart pour N jours.
- Les enveloppes d'événements ne sont jamais purgées. `fichiers` garde son trigger contre UPDATE ; seule la purge supprime.
- Migration : une base d'avant l'ADR reçoit la colonne `depose_le` à la date de la migration.

## Métriques (ADR 0015)

`GET /metrics` (texte Prometheus) sur POINTAGE_METRIQUES_ADRESSE, désactivé par défaut, pour la boîte comme pour le nœud. Requêtes par modèle de route et classe de statut (2xx, 3xx, 4xx, 429, 507, 5xx), histogramme des durées (hors attentes longues), attentes en cours, réveils (ok, retiré, échec), purge (nombre, dernière date), mémoire et durée de fonctionnement ; pour la boîte, totaux d'octets (enveloppes, fichiers, base), nombre de fichiers, de fichiers expirés, de boîtes, de boîtes au-delà de 80 % du quota et d'abonnements actifs. Jamais d'identifiant de boîte, d'adresse IP ni d'endpoint.

## Réveils (UnifiedPush, option)

Utilisés seulement par un téléphone où un distributeur UnifiedPush est déjà installé ; sans lui, l'appli passe par `attendre`.

Après chaque dépôt d'enveloppe réussi, la boîte réveille les téléphones abonnés pour qu'ils synchronisent. Le message ne porte aucun contenu utile (le texte « 1 »), chiffré comme l'exige UnifiedPush (RFC 8291, `aes128gcm`) et signé VAPID (RFC 8292) ; le téléphone lance sa synchro puis affiche lui-même une notification locale.

- Clé VAPID : créée au premier démarrage de `serve --boite`, rangée dans `<donnees>/vapid.cle` (droits 0600, secret, jamais versionné). `GET /boite/vapid` (publique) rend `{"cle":"<base64url>"}`, la clé publique (65 octets non compressés) que le téléphone donne à son distributeur. Contact VAPID (`sub`) : POINTAGE_VAPID_SUB, `mailto:admin@exemple.fr` par défaut.
- `POST /boite/{id}/abonnements` (en-tête `x-pointage-jeton`) : corps JSON `{"endpoint","p256dh","auth"}` (clés en base64url, fournies par le connecteur). 400 si la destination est refusée ou les clés invalides, 401 si le jeton est refusé, 429 au-delà de 50 abonnements actifs par boîte.
- Destination acceptée : `https://` seulement, 512 caractères au plus, sans identifiants (`@`), hôte ni adresse privée, loopback, lien local, CGNAT ou multicast (v4 et v6, y compris v4 mappée), ni nom local (`localhost`, `.local`, `.internal`, nom sans point), ni IPv4 écrite en décimal ou hexadécimal. Anti-SSRF : le nœud n'envoie jamais ailleurs. Limite connue : un nom de domaine public dont le DNS pointe vers une adresse privée n'est pas détecté. L'envoi ne suit aucune redirection.
- Stockage : tables `abonnements` et `abonnements_retires`, en ajout seul. Un abonnement actif = la ligne la plus récente d'un endpoint, tant qu'aucune ligne de retrait ne la cite. Réabonner le même endpoint ajoute une ligne (les nouvelles clés font foi) ; un abonnement identique n'ajoute rien.
- Envoi : tâche de fond (`spawn_blocking`, ureq), au plus un réveil par boîte toutes les 5 s (un dépôt pendant l'attente est couvert par le réveil prévu), TTL 86400, `Urgency: high`, délai de 10 s. Une réponse 404 ou 410 retire l'abonnement. Le journal ne montre que l'hôte du endpoint, jamais l'adresse complète.

## Fichiers (photos)

- Nom dans la boîte = hex(SHA-256("pointage-fichier-v1" || clé || hash_clair)) : sans la clé, le serveur ne relie pas le fichier à son empreinte en clair.
- Enveloppe de même format que les événements ; le clair est le fichier brut ; données associées = identifiant de boîte || hash_clair (ASCII).
- À l'ouverture, SHA-256(clair) doit valoir hash_clair, sinon refus.
- L'appareil dépose ses photos avant les enveloppes d'événements (liste `photos_boite`, distincte de celle du nœud) et télécharge après réception celles qui manquent.

## Côté appareil

`a_deposer` (événements locaux absents de la table `deposes`), `marquer_depose`, `recevoir_enveloppe` (ouvre, puis admission normale : signature, chaîne, rôle). Une enveloppe qui s'ouvre mais n'est pas admissible (elle devance son prédécesseur ou son canal) est rangée dans la table `en_attente` (ajout seul ; en attente = absente du journal) et réessayée après chaque réception réussie et chaque lot, tant qu'une passe ; une enveloppe qui ne s'ouvre pas est seulement comptée ; l'onglet Équipe affiche « N en attente ». ce qui vient de la boîte est marqué déposé. Quota par boîte et nombre de boîtes : voir Stockage. Limite de débit commune au nœud et à la boîte : 300 requêtes par minute et par source (adresse du client si POINTAGE_ENTETE_IP est réglé, sinon boîte ou clé d'appareil), refus 429.

## Rotation de la clé (ADR 0014)

- Époques : table `cles(epoque, cle)` ; une seconde clé pour une même époque (rotation concurrente) va dans `cles_concurrentes`. On ouvre une enveloppe avec toutes les clés de son époque.
- Adresse : identifiant, jeton et noms de fichiers dérivent de la clé d'époque 0, quelle que soit l'époque courante.
- `tourner_cle` (responsable) : 32 octets aléatoires, remis à chaque responsable et technicien en place par `boite.cle`. Remise : hex(éphémère X25519 32 | nonce 24 | XChaCha20-Poly1305), clé = SHA-256("pointage-cle-v1" || éphémère || destinataire || secret partagé), clé du destinataire = sa clé Ed25519 convertie en Montgomery.
- Scellement : clé de la dernière rotation qui précède l'événement dans le journal de l'appareil (donc `boite.cle` avec la clé d'avant).
- Trousseau : enveloppe d'époque n dont le clair est `{"trousseau": n-1, "cle": "<hex>"}`, déposée par l'auteur de la rotation (identifiant de dépôt `trousseau-<n>-<hash>`). Qui a la clé courante remonte ainsi les époques.
- Enveloppe qu'aucune clé connue n'ouvre : gardée dans `illisibles`, rouverte après chaque réception qui a ouvert quelque chose.

## Variante Worker Cloudflare (ADR 0023, prototype)

Même protocole, sous `boite-worker/`. Différences : `GET /boite/{id}/attendre` répond tout de suite ; chaque réponse porte `x-pointage-delai` (secondes avant la prochaine synchro : 30, puis 60, 180 et 900 selon la part du budget quotidien de requêtes consommée) ; au-delà du budget, les lectures donnent 429 et les dépôts passent ; pas de `/boite/vapid` ni d'abonnements (réponse 400) ; pas de métriques Prometheus (`x-pointage-mesure` avec POINTAGE_MESURES=1). Réglages : POINTAGE_BOITE_FICHIERS_JOURS, POINTAGE_BOITE_QUOTA_MO (200 par défaut), POINTAGE_BOITE_MAX (10), POINTAGE_REQUETES_JOUR (5 000) dans `wrangler.toml`.
