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

## Déploiement (à faire avec le titulaire du compte Cloudflare)

Rien n'est déployé par ce dépôt. Le compte, l'adresse et le domaine restent hors du dépôt.

1. Sur l'ordinateur qui déploie : Rust avec la cible wasm32, `worker-build`, Node 22 (voir « Essai en local »), puis `cd boite-worker && npm install`.
2. `npx wrangler login` : ouvre le navigateur pour se connecter au compte. `npx wrangler whoami` confirme le compte.
3. Relire les réglages de `wrangler.toml` (durée de vie des photos, quota par boîte, nombre de boîtes, budget de requêtes par jour). Les valeurs par défaut conviennent à une équipe d'environ 5 techniciens.
4. `npx wrangler deploy` : compile en Wasm, publie le Worker et crée les Durable Objects (migration `v1`). L'adresse `*.workers.dev` s'affiche à la fin ; au premier déploiement du compte, wrangler peut demander d'en choisir le sous-domaine (NON VÉRIFIÉ).
5. Essai de fumée avec l'adresse affichée (`I` = 64 caractères hexadécimaux, `J` = 64 autres, le jeton) :

       printf '\1\0\0\0\0aaaaaaaaaaaaaaaaaaaaaaaabb' | curl -i -X POST -H "x-pointage-jeton: $J" --data-binary @- "$URL/boite/$I"   # {"rang":1}
       curl -i -H "x-pointage-jeton: $J" "$URL/boite/$I?depuis=0"                                                                          # l'enveloppe en hexadécimal

   Les en-têtes de réponse portent `x-pointage-delai`. Une vraie boîte ne se crée que par l'appli (clé de l'entreprise) : ne laisse pas ces essais comme boîte de production, la limite du nombre de boîtes les compte.
6. Domaine à soi (facultatif) : tableau de bord Cloudflare, Workers & Pages, le Worker, Settings, Domains & Routes, Add, Custom Domain. La zone DNS du domaine doit être chez Cloudflare. Rien à changer dans le dépôt.
7. Appli : mettre l'adresse dans Paramètres comme adresse de boîte. Utiliser une appli qui contient la prise en charge de `x-pointage-delai` (ADR 0023) : une ancienne appli rappellerait `attendre` en boucle.

## Surveillance

- Tableau de bord du Worker : requêtes par jour (100 000 gratuites), erreurs, temps de calcul par requête (limite de 10 ms sur l'offre gratuite ; à relever après le premier vrai essai, NON VÉRIFIÉ en local).
- `npx wrangler tail` : journal en direct. Le Worker n'écrit que des erreurs internes, sans identifiant de boîte ni jeton.
- POINTAGE_MESURES = "1" : ajoute `x-pointage-mesure` (lignes lues et écrites) aux réponses, le temps d'un essai. À remettre à "0" ensuite.
- Quand une boîte consomme sa part du jour, le serveur allonge `x-pointage-delai` (60, 180, puis 900 s), puis refuse les lectures en 429. Les dépôts passent toujours. Au dépassement d'une limite du compte, la synchro s'arrête jusqu'à minuit UTC : les pointages restent sur les téléphones.

## Retour arrière et limites

- `npx wrangler rollback` revient à la version précédente du code ; `npx wrangler delete` supprime le Worker (les données de ses objets partent avec, NON VÉRIFIÉ : ne pas l'essayer sur une boîte utilisée).
- Aucune sauvegarde de la boîte n'est faite par ce dépôt. Chaque téléphone garde tout son journal, mais ce qu'il a déjà déposé n'est pas redéposé si la boîte est vidée : voir docs/backlog/boite-worker-client.md.
