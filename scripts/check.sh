#!/usr/bin/env sh
# Vérification unique du dépôt : format, lint, tests. Passe avant chaque commit et en CI.
set -eu
racine=$(git rev-parse --show-toplevel)
cd "$racine"
cargo fmt --all --check
cargo clippy --quiet --workspace --all-targets -- -D warnings
cargo test --quiet --workspace
for t in tests/*.test.mjs; do node "$t"; done
echo "check.sh : OK"
