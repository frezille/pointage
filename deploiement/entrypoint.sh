#!/bin/sh
# Au premier démarrage, crée l'entité entreprise si ENTREPRISE est fourni.
set -e
if [ -n "${ENTREPRISE:-}" ] && [ ! -f /donnees/journal.sqlite ]; then
  pointage-noeud --donnees /donnees init --entreprise "$ENTREPRISE"
fi
exec pointage-noeud --donnees /donnees serve --adresse 0.0.0.0:8080 --web /app/web
