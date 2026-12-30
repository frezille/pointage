# Boîte aux lettres sur Cloudflare Workers (prototype)

La boîte de `node/` (ADR 0006, 0015) réécrite pour un Worker, sans serveur à tenir (ADR 0023). Un Durable Object SQLite par boîte, même protocole que `docs/boite.md`. Rien n'est déployé par ce dépôt.

## Essai en local

Prérequis : Rust avec la cible `wasm32-unknown-unknown`, `cargo install worker-build --version 0.10.0 --locked`, Node 22.

    cd boite-worker
    npm install
    sh tests/lancer.sh      # lance workerd, rejoue 10 scénarios, nettoie

Les règles pures se testent sans Worker : `cargo test`. Le Worker se compile avec `worker-build --release` (lancé par wrangler).

## Réglages

`wrangler.toml`, section `[vars]` : durée de vie des fichiers, quota par boîte, nombre de boîtes, budget de requêtes par jour et par boîte (au-delà de 50 %, le serveur allonge le délai de synchro). POINTAGE_MESURES=1 ajoute `x-pointage-mesure` (lignes lues et écrites) pour mesurer.

## Déploiement

À faire avec le titulaire du compte Cloudflare : `npx wrangler login` puis `npx wrangler deploy`. Le nom de domaine et le compte restent hors du dépôt.
