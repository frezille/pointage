#!/usr/bin/env sh
# Lance le Worker en local (workerd, état jetable) avec les réglages d'essai, puis le test.
set -eu
cd "$(dirname "$0")/.."
etat=$(mktemp -d)
npx wrangler dev --local --port 8787 --persist-to "$etat" \
  --var POINTAGE_BOITE_QUOTA_MO:8 --var POINTAGE_BOITE_MAX:15 \
  --var POINTAGE_REQUETES_JOUR:40 --var POINTAGE_ESSAI_FICHIERS_MS:2000 \
  --var POINTAGE_MESURES:1 > "${TMPDIR:-/tmp}/boite-worker-essai.log" 2>&1 &
pid=$!
# workerd est un petit-fils du shell : on arrête tout le groupe quand le test finit.
trap 'pkill -P $pid 2>/dev/null; pkill -f "$etat" 2>/dev/null; kill $pid 2>/dev/null; rm -rf "$etat"' EXIT
for _ in $(seq 1 120); do
  if curl -s -o /dev/null http://127.0.0.1:8787/boite/x; then break; fi
  sleep 1
done
node tests/protocole.test.mjs
