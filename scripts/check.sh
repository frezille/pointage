#!/usr/bin/env sh
# Vérification unique du dépôt : format, lint, tests. Passe avant chaque commit et en CI.
set -eu
racine=$(git rev-parse --show-toplevel)
cd "$racine"
cargo fmt --all --check
cargo clippy --quiet --workspace --all-targets -- -D warnings
cargo test --quiet --workspace
for t in tests/*.test.mjs; do node "$t"; done
# Boîte Worker : règles testées sur la machine ; le protocole se rejoue avec boite-worker/tests/lancer.sh.
(cd boite-worker && cargo fmt --check && cargo clippy --quiet --all-targets -- -D warnings && cargo test --quiet)
echo "check.sh : OK"
