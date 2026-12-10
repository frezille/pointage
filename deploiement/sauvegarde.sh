#!/bin/sh
# Sauvegarde chiffrée du nœud (à lancer en cron, puis copier hors site).
# Usage : sauvegarde.sh /chemin/destination   (nécessite age : https://age-encryption.org)
# La clé publique age du destinataire est dans /etc/pointage/age.pub
set -eu
DEST=${1:?destination}
STAMP=$(date +%Y%m%d-%H%M)
TMP=$(mktemp -d)
sqlite3 /var/lib/pointage/journal.sqlite ".backup '$TMP/journal.sqlite'"
cp /var/lib/pointage/noeud.cle "$TMP/"
tar -C "$TMP" -cz . | age -R /etc/pointage/age.pub > "$DEST/pointage-$STAMP.tar.gz.age"
rm -rf "$TMP"
