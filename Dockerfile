# Image du nœud d'entreprise : binaire Rust + PWA.
FROM rust:1-bookworm AS build
WORKDIR /src
COPY node/Cargo.toml node/Cargo.lock ./
RUN mkdir src && echo 'fn main(){}' > src/main.rs && cargo build --release && rm -rf src
COPY node/src ./src
RUN touch src/main.rs && cargo build --release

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
