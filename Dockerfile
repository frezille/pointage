# Image du nœud d'entreprise : binaire Rust + PWA.
FROM rust:1-bookworm AS build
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

FROM debian:bookworm-slim
RUN \
    useradd --system --uid 10001 pointage && mkdir /donnees && chown pointage /donnees
COPY --from=build /usr/local/bin/pointage-noeud /usr/local/bin/
COPY web /app/web
COPY deploiement/entrypoint.sh /usr/local/bin/
USER pointage
VOLUME /donnees
EXPOSE 8080
ENTRYPOINT ["entrypoint.sh"]
