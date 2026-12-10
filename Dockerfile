# Image du nœud d'entreprise : binaire Rust + PWA.
FROM rust:1-bookworm AS build
WORKDIR /src
# Dépendances d'abord (couche en cache), avec des sources vides.
COPY Cargo.toml Cargo.lock ./
COPY core/Cargo.toml core/
COPY node/Cargo.toml node/
# ffi/ (pont Android) est membre de l'espace de travail mais n'entre pas dans l'image.
COPY ffi/Cargo.toml ffi/
RUN mkdir core/src node/src ffi/src && touch core/src/lib.rs ffi/src/lib.rs ffi/uniffi-bindgen.rs \
    && echo 'fn main(){}' > node/src/main.rs \
    && cargo build --release -p pointage-noeud && rm -rf core/src node/src
COPY core/src core/src
COPY node/src node/src
RUN touch core/src/lib.rs node/src/main.rs && cargo build --release -p pointage-noeud

FROM debian:bookworm-slim
RUN \
    useradd --system --uid 10001 pointage && mkdir /donnees && chown pointage /donnees
COPY --from=build /src/target/release/pointage-noeud /usr/local/bin/
COPY web /app/web
COPY deploiement/entrypoint.sh /usr/local/bin/
USER pointage
VOLUME /donnees
EXPOSE 8080
ENTRYPOINT ["entrypoint.sh"]
