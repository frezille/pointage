# Changelog

## Non publié

### Ajouté
- Accueil « Créer le nœud » (code d'installation à usage unique affiché dans les logs) ou « Rejoindre » (code, lien ou scan de QR).
- Onglet « Équipe » : liste des membres, invitations en QR créées par le responsable (requête signée, non rejouable).
- Format d'invitation v1, indépendant du transport (ADR 0001) : identifiant d'entreprise et clé du pair émetteur dans le lien.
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
- Mise à jour de l'appli : les fichiers sont servis en « no-cache » et le service worker revalide, pour qu'un proxy ou le navigateur ne serve plus une ancienne version après une mise à jour.
- Adhésion : message explicite quand la page n'est pas en HTTPS, au lieu d'un bouton grisé.
- PWA : un appareil inconnu du nœud (nœud réinitialisé) n'est plus bloqué sur « pas membre » : bouton « Réinitialiser » pour rejoindre à nouveau.
- PWA : une session expirée d'un proxy d'authentification devant le nœud est signalée, au lieu de passer pour une coupure réseau.

### Sécurité
- Export CSV : cellules commençant par =, +, -, @ neutralisées.
- Port publié limité à 127.0.0.1 par défaut.
