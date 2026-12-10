# Changelog

## Non publié

### Ajouté
- Nœud d'entreprise : entité entreprise, membres par invitation, journal en ajout seul d'événements signés Ed25519 et chaînés, heure de réception, commandes `verifier` et `sauvegarde`.
- PWA de pointage hors ligne : 7 pointages, corrections, oublis, vue semaine, export CSV, chantiers.
- Déploiement Docker (`docker-compose.yml`, `.env.example`).
- Règles du projet (CLAUDE.md), hooks git, `scripts/check.sh`, CI avec gitleaks.

### Licence
- AGPL-3.0.

### Corrigé
- Adhésion : message explicite quand la page n'est pas en HTTPS, au lieu d'un bouton grisé.

### Sécurité
- Export CSV : cellules commençant par =, +, -, @ neutralisées.
- Port publié limité à 127.0.0.1 par défaut.
