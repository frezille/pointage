#!/bin/sh
# Au premier démarrage, crée l'entité entreprise si ENTREPRISE est fourni.
# Sinon le nœud reste vierge et se crée depuis l'appli (code d'installation dans les logs).
set -e
if [ -n "${ENTREPRISE:-}" ] && [ ! -f /donnees/journal.sqlite ]; then
  pointage-noeud --donnees /donnees init --entreprise "$ENTREPRISE"
fi
exec pointage-noeud --donnees /donnees serve --adresse 0.0.0.0:8080 --web /app/web
