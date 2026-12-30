# Changelog

## Non publié

### Appli : délai de synchro demandé par la boîte (ADR 0023, proposé)
- Cœur : les réponses de la boîte portent leurs en-têtes (`Reponse.entetes`) ; `x-pointage-delai` (secondes) est retenu dans les réglages (`delai_boite`, effacé si la boîte n'en envoie plus, gardé si elle ne répond pas) et lu par `Appareil.delai_boite()`. Un 429 garde aussi son délai ; les pointages restent à déposer. Boîte Docker : aucun changement.
- Android : le transport rend les en-têtes ; la synchro de premier plan attend au moins le délai demandé ; avec une boîte à délai, le mode est « Périodiques » (pas de service à l'écoute, pas d'UnifiedPush), la synchro WorkManager de 15 min reste le filet. NON VÉRIFIÉ sur téléphone ; compile (Kotlin) dans le conteneur.
### Synchro dans le cœur Rust (ADR 0017)
- Règle d'architecture : l'affichage est natif de chaque système, tout le reste passe dans le cœur Rust, pour préparer une appli iOS sans réécrire la logique.
- La synchro (nœud, boîte, photos, maillons), l'adhésion par lien, la console du nœud, le rattachement par QR et la lecture des liens et des QR quittent le Kotlin pour `pointage-core` (modules `synchro` et `liens`). Android ne fournit plus que le transport HTTP (`TransportAndroid`), les tâches de fond et l'affichage.
- Les réglages de synchro (adresses, rangs lus, photos déposées ou expirées) passent des préférences Android à la base de l'appareil ; ils sont repris une fois, automatiquement, à la mise à jour.
- Messages d'erreur du nœud et de la boîte lisibles partout (champ « erreur » de la réponse).

### Total des heures avec tous les trajets (ADR 0021)
- Cœur : `Journee::total_min()` = retour − départ − pause, tous trajets compris ; `Totaux.total`. Le « sur site » reste calculé (total − trajets). Tests : somme avec trajets dépôt, domicile et autres, sans pause, brouillons.
- Appli Android, Semaine : le gros chiffre de l'en-tête, le total de chaque jour et de chaque pointage comptent les trajets. Le détail passe en icônes suivies de la durée (sur site, trajets dépôt, domicile, autres) avec libellé d'accessibilité ; la pause s'affiche à côté des horaires. Totaux de la semaine et de l'export calculés sur le même critère que les lignes (jour de la journée).
- Exports PDF et CSV : colonnes dans l'ordre du calcul (horaires, pause, total, dont sur site, dont trajets), règle écrite en tête du PDF. Le CSV (appli et console) change d'ordre de colonnes et gagne « Total (min) » : un tableur branché sur l'ancien ordre serait décalé.
- Titre du PDF corrigé (« PageFeuille d'heures » → « Feuille d'heures »).
- Console : l'API expose `total_min` ; seul le CSV change, les écrans de la console gardent leurs totaux « sur site » (à traiter avec une maquette).

### Corrections Semaine, retour et export
- Appli Android, Semaine : toucher la date d'un jour (même avec un pointage) ouvre le choix du chantier pour ce jour ; balayage horizontal de la liste pour changer de semaine ; la semaine regardée et la position de la liste sont gardées quand on ouvre un pointage puis qu'on revient.
- Appli Android, retour : pile de navigation générale dans `Etat` (`retour()`, `onglet()`, `remplacer()`), le retour revient à l'écran d'où l'on vient (fil ouvert depuis la semaine, saisie, paramètres, nouveau chantier). Les onglets de la barre basse repartent d'une pile vide.
- Appli Android, export : bouton Ouvrir (ACTION_VIEW sur le fichier via FileProvider) à côté de Partager.
- CI : l'action gitleaks reçoit le secret `GITLEAKS_LICENSE` (obligatoire pour une organisation).
- Cœur : `fetch_update` remplacé par `try_update` (déprécié, clippy refuse avec `-D warnings`).
- Installé et à essayer sur téléphone.

### Correction du chantier (ADR 0020)
- Cœur : type `canal.modification` pour corriger le motif (tout membre de terrain) ou le client (responsable) d'un chantier ouvert ; fiche du chantier calculée dans le cœur (`fiches_chantiers`, `clients_connus`), la dernière correction l'emporte. Tests : admission, droits, chantier clôturé, fiche, clients sans doublon.
- Appli Android : la feuille Infos (ⓘ) regroupe client, motif et équipements avec Enregistrer ; Clôturer et Rouvrir passent en bas de cette feuille et quittent la barre du fil. Les corrections s'affichent dans le fil.
- Console : client, motif et équipements suivent les corrections et les ajouts.

### Équipements en étiquettes (ADR 0019)
- Cœur : `canal.creation` porte une liste `equipements` (10 au plus), `equipement` garde le texte joint pour les anciennes versions. Nouveau type `canal.equipement` : un technicien ou un responsable ajoute des équipements à un chantier ouvert. Équipements connus d'un client déduits de ses chantiers (casse et accents ignorés), ancien texte compté comme une étiquette sans découpage. Tests : admission, suggestions du seul client, orthographe reprise, anciens chantiers.
- Appli Android : champ à étiquettes dans Nouveau chantier (Entrée ou virgule, propositions du client, étiquette nouvelle à liseré orange), bouton Infos dans le fil pour voir et ajouter des équipements, ligne « a ajouté l'équipement » dans le fil.
- Console : affiche la liste des équipements d'un chantier.

### Pointage brouillon (ADR 0018)
- Cœur : type `pointage.brouillon`, une journée sans chantier, modifiable ou supprimable par son auteur ; rattachée plus tard par une `pointage.journee` qui la cite (`brouillon`), une seule fois. Les brouillons ouverts comptent dans les heures (`brouillon`, `note` dans `Journee`). Tests : admission, modification, rattachement unique, suppression, brouillon d'un autre, calcul des heures.
- Appli Android : « Sans chantier » en tête du choix Pointer, saisie du brouillon avec note, ligne en pointillé « À rattacher » et bandeau dans Ma semaine, feuille Rattacher / Modifier / Supprimer, « Créer un chantier » puis rattacher (responsable). Export : chantier « À rattacher ».
- Console : un brouillon s'affiche « À rattacher » dans les heures et l'export CSV, avec sa note.
- Compatibilité : un nœud ou un téléphone pas encore à jour archive les brouillons sans les compter, sans bloquer la synchro.

### Boîte à mémoire courte et métriques (ADR 0015)
- Boîte : les photos expirent après `POINTAGE_BOITE_FICHIERS_JOURS` jours (30 par défaut, 0 = jamais), purge toutes les heures ; une photo purgée répond 410. Les messages et pointages ne sont jamais purgés. Les photos déjà déposées comptent à partir de la mise à jour.
- Appli : une photo expirée dans la boîte n'y est plus redemandée ; elle reste attendue du nœud. À déployer avec la boîte (l'ancienne appli prend le 410 pour une erreur de synchro).
- Nœud et boîte : métriques Prometheus `GET /metrics` sur `POINTAGE_METRIQUES_ADRESSE` (désactivées par défaut), sans dépendance. Seulement des totaux, jamais par boîte, adresse ni endpoint.

### Sécurité (rattachement et console)
- Nœud vierge : code de 6 caractères écrit dans ses logs au démarrage, demandé par sa page avant le QR, porté par le QR (version 2, `pointage-noeud:2:<code>:<origine>`) et vérifié par `POST /api/rattacher`. Cinq codes faux ferment la fenêtre (amendement de l'ADR 0010). L'appli refuse les QR de version 1.
- Console : avant « Ouvrir », le téléphone montre le navigateur qui a demandé la connexion, l'âge de la demande et, si le proxy la transmet, son adresse (`GET /api/console/defi/{defi}`, amendement de l'ADR 0009).

### Sécurité (épinglage)
- Dockerfile : images de base `rust:1-bookworm` et `debian:bookworm-slim` épinglées par empreinte.
- CI : actions GitHub épinglées par empreinte de commit (checkout, gitleaks, rust-toolchain avec `toolchain: stable`, setup-node).
### Sécurité (durcissement du nœud et de la boîte)
- Nœud et boîte : en-têtes de sécurité sur toutes les réponses (CSP stricte sans script ni style en ligne, `nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`). Les quatre styles en ligne de la console passent en classes CSS.
- Nœud et boîte : limite de débit sans dépendance, 300 requêtes par minute et par source, refus 429. La source est l'adresse du client si `POINTAGE_ENTETE_IP` nomme l'en-tête posé par le proxy, sinon la clé d'appareil ou la boîte.
- Nœud : un en-tête d'authentification signé ne sert qu'une fois (« requête déjà reçue »). Le téléphone signe avec un horodatage strictement croissant.
- Boîte : quota par boîte (`POINTAGE_BOITE_QUOTA_MO`) et nombre de boîtes hébergées (`POINTAGE_BOITE_MAX`, 10 par défaut), refus 507.
- Console : le journal n'est revérifié en entier que s'il a changé, ou au plus une fois par minute, au lieu de l'être à chaque rafraîchissement.

### Corrigé (démarrage)
- Appli Android : plantage au démarrage d'un téléphone responsable (verrou de rotation de clé utilisé par `init` avant d'être créé).

### Ajouté (sécurité : retrait d'un membre, rotation de clé)
- Cœur : type `membre.exclusion` (ADR 0013). Un responsable retire un membre ou le nœud ; tous les pairs admettent sa chaîne jusqu'à `seq_max`, rien après, et lui refusent toute lecture (nœud, console). Tests : retrait, chaîne hors ligne admise, événements masqués au-delà de `seq_max`, cas interdits, nœud retiré.
- Cœur : rotation de la clé de la boîte (ADR 0014) : type `boite.cle`, remise X25519 depuis les clés Ed25519 (sans nouvelle dépendance), trousseaux pour relire l'historique, adresse fixée par la clé d'époque 0, enveloppes illisibles gardées puis rouvertes. Tests : remise, trousseau, retiré qui ne lit plus la suite, nouveau venu qui remonte l'historique, admission.
- Appli Android : « Retirer de l'équipe » dans la feuille d'un membre, feuille du nœud avec « Retirer le nœud », confirmation, section « Retirés ». Rotation automatique après un retrait et quand une invitation est annulée, expirée ou utilisée. Le lien d'invitation porte `n` et `k0` après une rotation.
- Console : membre retiré en fin de liste, estompé, badge « Retiré », fiche « Retiré le … par … ».

### Sécurité (rattachement par QR)
- Appli Android : un QR « Rattacher ce nœud » est refusé quand l'entreprise a déjà un nœud (« Ton entreprise a déjà un nœud. »), au scan et avant tout envoi. Un faux QR ne peut plus faire remettre le journal à un serveur tiers ni changer le nœud du téléphone. L'invitation créée par le rattachement vaut 10 min au lieu d'1 h (amendement de l'ADR 0010).

### Corrigé (dates lisibles)
- Console : les dates de pointage s'affichent « mar. 8 déc. » au lieu de « 2026-12-08 » (aperçu de la liste des chantiers, pointage annulé, détail, rapport). L'export CSV garde le format ISO, pour les tableurs.

### Modifié (correction d'un pointage)
- Appli Android : toucher un pointage (le mien, ou n'importe lequel pour un responsable, comme l'admission du cœur) ouvre une feuille du bas à la place du dialogue : résumé de la journée, « Corriger » (saisie pré-remplie), « Annuler la journée » (motif obligatoire). Même événement `correction` qu'avant.
- Fil : la ligne de correction devient une phrase datée (« Vous avez corrigé le pointage du mer. 10 déc. · erreur », « Marc a corrigé le pointage de Léa du jeu. 11 déc. · motif »). Une journée annulée garde sa bulle (horaires barrés, point gris, « annulé ») ; « · corrigé » seulement si le cœur le marque.

### Ajouté (chantiers clôturés à la demande)
- Nœud : `GET /api/evenements?differer=1` remplace les messages d'un chantier clôturé par des maillons (hash, auteur, seq, prec, type, canal), sauf le dernier événement d'un auteur ; `GET /api/evenements/canal/{canal}` rend ses messages en entier (ADR 0012).
- Cœur : maillons posés à leur place dans la chaîne avec un rang réservé, comblés par le contenu s'il correspond, traversés par `verifier_tout` ; rattacher un nœud exige un historique complet. Tests (ordre identique à celui du nœud après comblement, maillon hors chaîne, type non différable, contenu qui ne correspond pas).
- Appli Android : messages d'un chantier clôturé chargés à l'ouverture du fil, rattrapage d'un chantier par synchro en Wi-Fi. Permission `ACCESS_NETWORK_STATE` (déjà ajoutée par WorkManager).

### Ajouté (console en direct)
- Console : un événement admis par le nœud apparaît aussitôt. Attente longue `GET /api/console/attendre` (25 s au plus, réveillée à chaque admission) à la place du rechargement toutes les 30 s ; pendant la lecture d'un détail, le rechargement attend sa fermeture.

### Ajouté (export des heures)
- Appli Android, onglet Semaine : bouton rond d'export à côté de « Pointer », feuille « Exporter mes heures » (semaine affichée, mois en cours, mois précédent ; PDF ou CSV), partage par la feuille Android via un FileProvider limité à `cacheDir/exports/`. CSV identique à celui de la console (colonnes, « ; », CRLF, BOM, cellules neutralisées) ; PDF A4 avec PdfDocument (pagination, total, pied). Aucune dépendance.

### Modifié (cœur)
- Une journée n'est marquée « corrigée » (avec son motif) que si la correction vient d'un autre auteur que celui de la journée. Une auto-correction s'applique sans marque. Vaut pour la Semaine, la console et les exports. Tests Rust.

### Ajouté (console web du nœud)
- Nœud : console web pour les responsables (ADR 0009), en lecture seule. Connexion par QR signé avec le téléphone (défi de 60 s, secret gardé par le navigateur, cookie HttpOnly Secure SameSite=Strict de 12 h, sessions en mémoire, rôle revérifié à chaque requête). Routes `/api/console/…` : défi, acceptation, session, données (heures calculées par le cœur), état (intégrité, place prise, sessions), photos, déconnexion, fermeture d'une session. Le défi est masqué dans les logs. Tests Rust (défi expiré, déjà utilisé, mauvais secret, session expirée, plafonds, cookie, QR).
- Console (`web/`) : remplace la PWA de test. Chantiers et fils en lecture, heures de l'équipe par semaine ou par mois, filtre par chantier, détail d'un pointage (correction, signature, réception), export CSV, rapport d'intervention à imprimer, équipe, état du nœud et sessions. Palette `CouleursFil`. Tests JS (export CSV neutralisé, périodes, chantiers).
- Appli Android : Paramètres, « Scanner le code du nœud » (responsable, nœud réglé) : scan du QR, refus d'un QR d'un autre nœud, confirmation, signature envoyée au nœud. Aucune dépendance.

### Ajouté (rattachement du nœud par QR)
- Nœud : un nœud vierge affiche « Rattacher ce nœud » avec un QR pendant les 10 minutes qui suivent son démarrage (ADR 0010). Routes `GET /api/console/rattachement` et `POST /api/rattacher` (même adoption que `POINTAGE_INVITATION`, qui reste possible). Tests Rust (fenêtre, origines acceptées, adoption du journal complet avec rôles et refus).
- Appli Android : Paramètres, « Scanner le code du nœud » lit les deux QR (console et rattachement). Pour un nœud vierge : adresse affichée, confirmation, invitation « nœud » créée, journal complet envoyé, adresse du nœud réglée.

### Corrigé
- Photos : le pair à qui une photo manque la réclame (ADR 0011). Route `GET /api/fichiers/manquants` sur le nœud ; à chaque synchro, l'appli dépose celles qu'elle a, quel qu'en soit l'auteur (dont celles reçues par la boîte). Corrige les photos absentes d'un nœud rattaché après coup. L'appli ne télécharge plus d'office les photos d'un chantier clôturé : seulement à l'ouverture de son fil.
- Console : l'attente du scan s'arrête quand l'onglet est caché, et après 5 codes expirés sans scan (bouton « Afficher un code ») ; plus de requête toutes les 2 s sans fin.

### Retiré
- PWA de test (pointage depuis un navigateur), son calcul des heures en JavaScript et ses tests. Un `sw.js` minimal désinstalle l'ancien service worker.

### Ajouté (annulation d'invitation)
- Cœur : type `invitation.annulation` (ADR 0008), émis par un responsable ; l'adhésion avec un code annulé est refusée. Tests Rust (adhésion refusée après annulation, technicien refusé, code inconnu, double annulation, invitation déjà utilisée). Nœud et téléphones à mettre à jour ensemble.
- Appli Android : appui long sur une invitation en cours (responsable) ouvre une feuille « Annuler l'invitation » ; le même bouton figure dans la feuille du QR. Les invitations annulées disparaissent de l'équipe, le type n'apparaît pas dans le fil. Aucune dépendance.

### Ajouté (invitation et rôles)
- Cœur : type `membre.role` (ADR 0007), changement de rôle par un responsable ; le rôle effectif sert à toutes les vérifications. Tests Rust (promotion puis chantier, rétrogradation, technicien refusé, dernier responsable, cible inconnue ou nœud, rôle identique). `membres()` renvoie aussi la date d'adhésion. Nœud et téléphones à mettre à jour ensemble.
- Appli Android : « Inviter » crée tout de suite une invitation technicien et ouvre une feuille du bas avec le QR, le code et « Partager le lien » (plus de formulaire, plus de prénom d'invité) ; toucher un membre (responsable seulement) ouvre le choix du rôle ; le fil affiche « Marc devient responsable » en ligne système. Aucune dépendance.
- Appli Android : « Inviter » réaffiche l'invitation technicien encore valable plus d'un jour au lieu d'en créer une nouvelle à chaque appui.

### Ajouté (équipe et paramètres)
- Appli Android : onglet Équipe refondu selon la maquette validée (membres avec rôle et « actif à 9:12 » d'après leur dernier événement reçu, nœud, invitations en cours avec expiration, bouton « Inviter » orange) et écran Paramètres ouvert par un engrenage dans le bandeau des trois onglets (profil, synchronisation avec dernière synchro réussie et envois en attente, adresses de la boîte et du nœud, notifications, à propos). Une invitation est « en cours » tant qu'aucune adhésion n'utilise son code (SHA-256 du code = `code_hash`) ; le prénom invité et le lien ne sont gardés que sur le téléphone créateur, qui peut réafficher le QR. Palette ajoutée à `CouleursFil`, `Champ` accepte une action de clavier. Aucune dépendance, format du journal inchangé.

### Ajouté (écran Semaine)
- Appli Android : onglet Semaine selon la maquette validée (thème sombre, palette exacte, `bande`, `feuille` et `voile` ajoutés à `CouleursFil`) : en-tête avec numéro de semaine ISO, total sur site, trajets dépôt/domicile/autres et pauses ; liste du lundi au dimanche avec total du jour, pointages à filet orange (corrigé signalé, toucher ouvre le fil) et « Rien · Pointer » pour rattraper un oubli. Bouton « Pointer » et feuille de choix du chantier (ouverts seulement, dernier utilisé en tête) ; `Vue.Saisie` reçoit un `jour` initial. Aucune dépendance ajoutée.

### Ajouté (écran Nouveau chantier)
- Appli : un seul style de champ de saisie partout ; la hauteur ne change plus quand on commence à taper.
- Appli Android : la boîte de dialogue de création devient un écran plein selon la maquette validée (thème sombre, palette exacte ajoutée à `CouleursFil`) : client obligatoire avec suggestions des clients déjà connus, équipement, motif en puces ou libre, bouton « Créer » en pilule orange. Le fil du nouveau chantier s'ouvre directement. Format de `canal.creation` inchangé.

### Ajouté (chantiers non lus)
- Appli Android : liste des chantiers selon la maquette validée (palette exacte, sombre et claire dans `CouleursFil`, barre basse en simple ligne sans indicateur Material), ligne avec avatar, auteur et aperçu du dernier événement, heure (H:mm, « hier », jour abrégé), chantier clos estompé. Non lus : messages, photos et pointages d'autres auteurs après le dernier vu (hash par chantier dans les réglages du téléphone, mis à jour fil ouvert), nom en gras, heure et pastille orange, total sur l'onglet Chantiers. À la mise à jour, l'historique existant est marqué lu une seule fois.

### Ajouté (fil en bulles)
- Appli Android : fil sobre façon messagerie. Bulles neutres (coin côté auteur réduit, ni bordure ni ombre), nom de l'auteur en gris au-dessus au changement d'auteur, séparateurs de jour (Aujourd'hui, Hier) en simple texte, heure (et date si pas aujourd'hui) au toucher, statut de mes événements en bas à droite de la bulle (horloge en attente, coche envoyé : confirmé par le nœud ou déposé dans la boîte). Pointage en bulle ordinaire : point orange, « 7 h 30 – 16 h 45 », temps sur site dessous, détail au toucher, annulé = heures barrées ; appui long : corriger ou annuler. Photo aux coins arrondis dans la bulle. Cœur : `Journal::envoyes`, pont : `statuts_envoi`. Pas de « reçu par les autres » (demanderait un accusé dans le journal).

### Décisions
- Correctifs : plantage de l'appli au démarrage (ViewModel créé dans un snapshot Compose en lecture seule), erreur « Mutex.lock » sur l'écran Chantiers (verrou initialisé après la première synchro), notifications de messages en bandeau avec son et vibration, l'appui sur une notification ouvre le fil du chantier.
- Appli : synchro automatique quand l'appli est visible (10 s sur un fil ouvert, 30 s ailleurs, et au retour au premier plan) ; l'invitation affiche le rôle choisi.
- Boîte : plafond de stockage de 1 Gio, réglable par POINTAGE_BOITE_MAX_MO, avec un refus 507 au-delà.
- ADR 0006 (accepté) : synchronisation sans nœud par une boîte aux lettres qui ne stocke que des événements chiffrés par une clé de l'entreprise.

### Ajouté (notifications directes)
- Boîte : `GET /boite/{id}/attendre?depuis=N` (attente longue, 50 s, 200 attentes au plus, 429 au-delà). Appli Android : service de premier plan `ServiceAttente` (remoteMessaging) qui l'écoute, synchronise et notifie, relancé au démarrage du téléphone ; interrupteur « Notifications en arrière-plan » dans Équipe. UnifiedPush devient une option, utilisée seulement si un distributeur est déjà installé ; plus de mention de ntfy dans l'appli. Aucune dépendance ajoutée.

### Ajouté (réveils UnifiedPush)
- Boîte : réveil des téléphones à chaque dépôt par UnifiedPush (ntfy), message vide chiffré (RFC 8291) et signé VAPID : `GET /boite/vapid`, `POST /boite/{id}/abonnements` (https seul, anti-SSRF, 50 abonnements par boîte), clé `vapid.cle`, POINTAGE_VAPID_SUB, regroupement à un réveil par 5 s, retrait des abonnements sur 404/410. Appli Android : enregistrement auprès du distributeur, abonnement à la boîte, synchro au réveil puis notification locale (jamais pour mes propres événements), permission POST_NOTIFICATIONS ; le WorkManager de 15 min reste en filet.
- Dépendances accordées : `org.unifiedpush.android:connector` 3.3.6 (Android), `web-push-native` 0.6.0 et `ureq` 3.6.0 avec rustls (nœud ; transitives notables : jwt-simple, p256, ece-native, aws-lc-rs, rustls). Pas d'OpenSSL.

### Ajouté (ADR 0006)
- Boîte : les photos (`message.photo`) passent par la boîte, chiffrées avec la clé d'entreprise (`PUT/GET /boite/{id}/fichiers/{nom}`, nom = SHA-256 dérivé de la clé, plafond et refus 507 communs avec les enveloppes), synchro Android et Worker.
- Boîte aux lettres chiffrée : enveloppes XChaCha20-Poly1305 (crate `chacha20poly1305` 0.11), clé d'entreprise créée sur l'appareil et transmise dans le lien d'invitation (fragment `k`), `serve --boite` du nœud (`POST/GET /boite/{id}`, stockage `boite.sqlite` en ajout seul), synchro Android par boîte (dépôt, lecture, rejoindre sans nœud), pont UniFFI. Format et routes : docs/boite.md.

### Ajouté (ADR 0005)
- Appli Android : mode autonome (création de l'entreprise sur le téléphone, `Appareil.creer_entreprise`), section Nœud dans Équipe (invitation rôle nœud, adresse, synchro), scan et affichage de QR (zxing-android-embedded 4.3.0, sans Google Play), synchro périodique en arrière-plan (WorkManager 2.12.0). `busy_timeout` SQLite de 5 s dans le cœur.
- Appli Android (`android/`, debug) : rejoindre par lien ou code, liste des chantiers (création par le responsable), fil du chantier, saisie et correction d'une journée, semaine. Messages et photos plus tard.
- Type `message.texte` : message dans le fil d'un chantier ouvert, émis par un responsable ou un technicien.
- Appli Android : messages dans le fil, clôture et réouverture d'un chantier, onglet Équipe (membres, invitation partagée depuis le téléphone).
- Photos dans le fil : type `message.photo` (référence au fichier par son SHA-256, 5 Mo au plus), routes du nœud `PUT /api/fichiers/{hash}` et `GET /api/fichiers/{hash}` (en-tête `x-pointage-auth` signé sur « METHODE /api/fichiers/{hash} ts », hash vérifié, écriture atomique dans `<donnees>/fichiers/`), appli Android : sélecteur de photo, réduction JPEG 1600 px, vignette et plein écran, envoi et téléchargement à la synchro.
- Pont UniFFI `pointage-ffi` (`ffi/`) ; le cœur sait rejoindre une entreprise par le nœud, recevoir l'historique, suivre les envois confirmés et calculer les journées effectives.

### Ajouté (ADR 0003)
- Admission en deux étages : règles communes à tout événement, puis règles du type s'il est connu. Un type inconnu venant d'un responsable ou d'un technicien est archivé et relayé ; il ne crée aucun droit. Champ `apercu` de repli.
- Type `pointage.journee` : journée saisie à la main (départ, retour, trajets, pause), temps sur site calculé, une par jour et par chantier, corrigeable (`remplace`) ou annulable.
- PWA : bouton « Saisir une journée », journées dans « Journal » (corriger, annuler) et dans la semaine et l'export, contenus inconnus affichés par leur aperçu.
- `docs/types.md` : référence des types.

### Modifié
- Le journal (format, signatures, admission, SQLite) devient la bibliothèque `pointage-core` (dossier `core/`), partagée par le nœud et bientôt par l'appli Android. Espace de travail Cargo à la racine ; binaire dans `target/release/`. Aucun changement de comportement ni de format.

### Décisions
- ADR 0003 : types d'événements extensibles (admission en deux étages, types inconnus archivés et relayés) et pointage en saisie manuelle `pointage.journee`. Pas encore implémenté.
- ADR 0004 : appli Android en Kotlin et Jetpack Compose, cœur Rust partagé avec le nœud via UniFFI, Iroh 1.0.

### Ajouté
- Le nœud est un pair muet (ADR 0002, format v2) : l'entreprise naît sur un appareil (genèse signée), les invitations sont signées par un responsable (seul le hash du code est journalisé), chaque appareil signe sa propre adhésion. Le nœud rejoint l'entreprise avec une invitation « nœud » donnée dans `POINTAGE_INVITATION`. Fin du code d'installation et des commandes `init` et `invite`.
- Accueil « Créer l'entreprise » ou « Rejoindre » (code, lien ou scan de QR).
- Onglet « Équipe » : liste des membres, invitations en QR, invitation du nœud.
- Format d'invitation indépendant du transport (ADR 0001, mis à jour par l'ADR 0002) : identifiant d'entreprise dans le lien.
- Nœud d'entreprise : entité entreprise, membres par invitation, journal en ajout seul d'événements signés Ed25519 et chaînés, heure de réception, commandes `verifier` et `sauvegarde`.
- PWA de pointage hors ligne : 7 pointages, corrections, oublis, vue semaine, export CSV, chantiers.
- Déploiement Docker (`docker-compose.yml`, `.env.example`).
- Règles du projet (CLAUDE.md), hooks git, `scripts/check.sh`, CI avec gitleaks.

### Licence
- AGPL-3.0.

### Ajouté (diagnostic)
- Nœud : logs anonymes, une ligne par appel d'API et la raison de chaque refus (adhésion, envoi, lecture), appareil identifié par 8 caractères de sa clé.
- PWA : rechargement automatique quand le nœud sert une nouvelle version de l'appli (empreinte des fichiers exposée par `/api/info`), sauf pendant une saisie.

### Corrigé
- Image du nœud : caches de compilation (registre cargo, target) en caches BuildKit, pour que les reconstructions successives ne fassent plus grossir le disque ; `.dockerignore` élargi ; `docker image prune -f` documenté après une mise à jour.
- Mise à jour de l'appli : les fichiers sont servis en « no-cache » et le service worker revalide, pour qu'un proxy ou le navigateur ne serve plus une ancienne version après une mise à jour.
- Adhésion : message explicite quand la page n'est pas en HTTPS, au lieu d'un bouton grisé.
- PWA : un appareil inconnu du nœud (nœud réinitialisé) n'est plus bloqué sur « pas membre » : bouton « Réinitialiser » pour rejoindre à nouveau.
- PWA : une session expirée d'un proxy d'authentification devant le nœud est signalée, au lieu de passer pour une coupure réseau.

### Sécurité
- Export CSV : cellules commençant par =, +, -, @ neutralisées.
- Port publié limité à 127.0.0.1 par défaut.
