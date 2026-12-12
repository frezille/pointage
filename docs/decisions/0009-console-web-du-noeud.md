# ADR 0009 : console web du nœud, en lecture seule, ouverte par le téléphone

Date : 2026-12-12. Statut : accepté.

## Contexte

La PWA de test (`web/`) était un appareil membre de plus : sa propre clé dans le navigateur, sa propre logique d'admission et de calcul des heures en JavaScript, déjà en retard sur le cœur Rust (rôles, ADR 0007). L'appli Android l'a remplacée sur le terrain. Il manque en revanche une vue de bureau pour le responsable : les heures de toute l'équipe, l'export, les fils des chantiers, l'état du nœud. Le nœud a déjà tout le journal en clair (ADR 0002) : c'est lui qui doit servir cette vue.

## Décision

1. `web/` devient la console du nœud, servie par le nœud. Elle ne fait que lire et exporter : aucune route de la console n'écrit dans le journal, et le nœud ne signe jamais au nom de quelqu'un.
2. Connexion par le téléphone, sans mot de passe ni clé dans le navigateur :
   - le navigateur demande un défi (`POST /api/console/defi`) : 128 bits, valable 60 s, avec un secret de 256 bits que seul ce navigateur reçoit ;
   - le nœud affiche le défi en QR : `pointage-console:1:<16 premiers caractères de la clé du nœud>:<défi>` ;
   - le téléphone d'un responsable le scanne, vérifie que la clé est celle du nœud de son entreprise, demande confirmation, puis signe « POST /api/console/defi/<défi>/accepter » avec l'en-tête habituel `x-pointage-auth` et l'envoie à son propre nœud ;
   - le navigateur réclame sa session avec le défi et le secret (`POST /api/console/session`). Le nœud pose un cookie `HttpOnly; Secure; SameSite=Strict; Path=/api/console` de 12 h. Le défi ne sert qu'une fois.
3. Réservé aux responsables (rôle effectif, ADR 0007), revérifié à chaque requête : un responsable rétrogradé perd aussitôt sa session.
4. Défis et sessions vivent en mémoire du nœud, plafonnés (100 défis, 50 sessions). Le nœud ne garde que le SHA-256 des jetons et des secrets. Un redémarrage ferme toutes les sessions.
5. Les heures sont calculées par le cœur (`heures::journees_effectives`, corrections appliquées), pas par le navigateur. Le navigateur fait seulement les totaux, les périodes et l'export CSV (cellules =, +, -, @ neutralisées).
6. Routes : `donnees` (membres, événements, journées), `etat` (intégrité, place prise, sessions), `fichiers/{hash}`, `deconnexion`, `sessions/{id}/fermer`. Le défi est masqué dans les logs.

## Alternatives écartées

- Mot de passe ou jeton d'administration dans le `.env` : un second mécanisme d'identité à côté des clés d'appareil, un secret à transmettre et à faire tourner, et un accès qui ne suit pas les changements de rôle.
- Navigateur appareil membre avec sa propre clé (WebCrypto, comme l'ancienne PWA) : il faut un lien entre une personne et ses appareils (non décidé), un double du cœur en JavaScript ou en WASM, et du CORS vers la boîte aux lettres.
- Écriture depuis la console confirmée par le téléphone : retenue pour plus tard si le besoin apparaît ; la lecture et l'export couvrent l'usage visé.

## Conséquences

- La PWA de test disparaît : plus de pointage depuis un navigateur. Un `sw.js` minimal désinstalle l'ancien service worker et vide ses caches.
- La console exige le HTTPS (cookie `Secure`), sauf sur `localhost`.
- Le nœud doit être membre de l'entreprise : une entreprise sans nœud (boîte aux lettres seule) n'a pas de console. Le nœud ne lit pas la boîte : il ne voit que ce que les téléphones lui envoient.
- Risque résiduel, comme toute connexion par QR : un responsable qui scanne le QR d'un écran piégé, relayé depuis le vrai nœud, ouvre une session à l'attaquant. La confirmation sur le téléphone le rappelle ; la session reste limitée à la lecture et à 12 h, et se ferme depuis l'écran « Nœud ».
- Le nœud et l'APK se déploient ensemble pour la connexion. Les anciens pointages à 7 boutons (type `pointage`) n'apparaissent pas dans les heures de la console, comme dans l'appli.
