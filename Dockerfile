# Images de base épinglées par empreinte : une étiquette déplacée ne change pas
# ce qui est construit. Mise à jour : docker buildx imagetools inspect <image>.
# Image du nœud d'entreprise : binaire Rust + PWA.
FROM rust:1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY core core
COPY node node
# ffi/ (pont Android) est membre de l'espace de travail : copié pour que cargo
# lise l'espace, mais il n'est pas compilé dans l'image.
COPY ffi ffi
# Registre cargo et dossier target en caches BuildKit : réutilisés d'un build à
# l'autre, ils n'entrent dans aucune couche d'image et ne se dupliquent donc pas
# à chaque reconstruction. Le binaire est copié hors du cache pour l'étape suivante.
RUN --mount=type=cache,id=pointage-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=pointage-cargo-target,target=/src/target \
    cargo build --release -p pointage-noeud \
    && cp target/release/pointage-noeud /usr/local/bin/pointage-noeud

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN \
    useradd --system --uid 10001 pointage && mkdir /donnees && chown pointage /donnees
COPY --from=build /usr/local/bin/pointage-noeud /usr/local/bin/
COPY web /app/web
COPY deploiement/entrypoint.sh /usr/local/bin/
USER pointage
VOLUME /donnees
EXPOSE 8080
ENTRYPOINT ["entrypoint.sh"]
