#!/bin/sh
# Le nœud est un pair muet (ADR 0002) : il ne crée pas l'entreprise, il la rejoint
# avec l'invitation donnée dans POINTAGE_INVITATION.
set -e
exec pointage-noeud --donnees /donnees serve --adresse 0.0.0.0:8080 --web /app/web
