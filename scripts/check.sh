#!/usr/bin/env sh
# Vérification unique du dépôt : format, lint, tests. Passe avant chaque commit et en CI.
set -eu
racine=$(git rev-parse --show-toplevel)
cd "$racine/node"
cargo fmt --check
cargo clippy --quiet --all-targets -- -D warnings
cargo test --quiet
cd "$racine"
for t in tests/*.test.mjs; do node "$t"; done
echo "check.sh : OK"
