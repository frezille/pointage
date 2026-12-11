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
- Nœud pair muet (ADR 0002, format v2) : tests Rust d'admission (genèse seulement par adoption, invitation « nœud » exigée, code à usage unique, nœud qui ne pointe pas, v1 refusée) ; parcours testé dans Chromium headless : création sur le PC, invitation du nœud, rattachement par POINTAGE_INVITATION, invitation QR d'un technicien, code faux refusé, adhésion, journal intègre. NON VÉRIFIÉ : scan avec la caméra sur un vrai téléphone (BarcodeDetector).
- Licence : AGPL-3.0 (décidée le 2026-12-10).
- Ouvert : identifiants français ou anglais (docs/backlog/identifiants-anglais.md).
- Appli Android cadrée (2026-12-10) : ADR 0003 (types extensibles, pointage en saisie manuelle pour le MVP) et ADR 0004 (stack). Rien d'implémenté.
- Cœur Rust `pointage-core` (core/) extrait du nœud, sans changement de comportement (ADR 0004, étape 1) : tests Rust et JS identiques, parcours création, invitation du nœud, rattachement, chantier et `verifier` refait en local dans Chromium headless. Compilation hors Docker reproduite à l'identique (dépendances puis sources). Image Docker compilée par l'utilisateur sur sa machine (2026-12-10).
- Admission en deux étages et `pointage.journee` (ADR 0003) : tests Rust (type inconnu, administration, journée, doublon, amplitude, correction, annulation) et JS (tests/journee.test.mjs) ; parcours headless avec le nœud : saisie, doublon refusé, correction, semaine, `verifier`. Saisie vérifiée par l'utilisateur sur son téléphone (2026-12-10). NON VÉRIFIÉ : affichage d'un type inconnu dans la PWA (aucun client ne sait encore en émettre).
- Image du nœud : caches BuildKit pour cargo (registre, target), plus de couche de dépendances dupliquée à chaque build. NON VÉRIFIÉ : build sur la VM (attente de la fin du nettoyage du disque).
- Appli Android v1 (ADR 0005, branche feat/appli-android) : tests Rust (appareil qui rejoint et reçoit l'historique, autre entreprise refusée, journées effectives) ; APK debug compilé dans le conteneur (AGP 9.5.3, compileSdk 37, NDK 30). Ajouts : `message.texte` (tests Rust : accepté, vide, trop long, chantier clos puis rouvert, nœud refusé), messages, clôture et onglet Équipe dans l'appli. NON VÉRIFIÉ : exécution sur un téléphone, invitation créée depuis l'appli puis utilisée, synchro réelle avec le nœud, rendu des écrans. Limites : clé de l'appareil non chiffrée par le Keystore, semaine sans les anciens pointages à 7 boutons (docs/backlog/appli-android.md).
- Photos (branche feat/appli-android) : `message.photo` (tests Rust : accepté, hash invalide ou en majuscules, trop gros, vide, légende trop longue, chantier clos, nœud refusé), validation du hash des fichiers (tests nœud), APK debug compilé. NON VÉRIFIÉ : routes `PUT/GET /api/fichiers/{hash}` appelées pour de vrai (pas de test HTTP), sélecteur de photo, réduction, vignette et plein écran sur un téléphone, envoi puis téléchargement entre deux appareils. Limites : pas de nettoyage des fichiers orphelins, pas de légende saisie dans l'appli, la PWA affiche l'aperçu « Photo » seulement.
- Appli Android, mode autonome (création sur le téléphone, nœud relié plus tard), QR, synchro WorkManager : test Rust (création, pointage, adoption par un nœud), check.sh vert, APK debug compilé. NON VÉRIFIÉ : exécution sur un téléphone, scan caméra, adoption réelle du nœud depuis l'appli.
- Appli Android jugée fonctionnelle par l'utilisateur sur son téléphone (2026-12-11), usage quotidien à partir de cette date.
- ADR 0006 accepté (2026-12-11) : synchro sans nœud par une boîte aux lettres chiffrée. Rien d'implémenté.
- Prochaine action : implémenter l'ADR 0006 (plan à valider), puis une semaine de pointage en usage réel.
