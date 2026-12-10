# État d'avancement

Étape en cours : 0, nœud d'entreprise + pointage.

- Fait : nœud (journal signé, entreprise, membres, invitations), PWA de pointage, Docker, règles du projet.
- Testé : calcul des heures (tests/), parcours complet dans Chrome headless, image Docker d'exécution.
- Vérifié par l'utilisateur : compilation Docker sur sa machine. Adhésion impossible en HTTP hors localhost (contexte non sécurisé), message affiché.
- Vérifié par l'utilisateur (2026-12-10) : adhésion et synchro sur un vrai téléphone Android, derrière un tunnel HTTPS avec proxy d'authentification.
- Diagnostic : logs anonymes du nœud ; écran « appareil inconnu » avec réinitialisation, testé dans Chromium headless (nœud remplacé, appareil inscrit avant ou après le contrôle).
- Mises à jour de l'appli : fichiers en « no-cache » et revalidation par le service worker (testé en local ; NON VÉRIFIÉ derrière un cache de CDN).
- Rechargement automatique de l'appli ouverte après une mise à jour du nœud (testé dans Chromium headless).
- NON VÉRIFIÉ : message « session expirée » derrière un vrai proxy d'authentification (seulement raisonné sur le comportement de fetch avec redirect "manual").
- Accueil Créer/Rejoindre et invitations QR : testés dans Chrome headless (installation, code faux, invitation, adhésion par lien, refus d'une invitation d'une autre entreprise), QR relu par un décodeur. NON VÉRIFIÉ : scan avec la caméra sur un vrai téléphone (BarcodeDetector).
- Licence : AGPL-3.0 (décidée le 2026-12-10).
- Ouvert : identifiants français ou anglais (docs/backlog/identifiants-anglais.md).
- Prochaine action : premier déploiement réel, puis une semaine de pointage en usage réel.
