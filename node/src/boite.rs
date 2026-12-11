//! Boîte aux lettres (ADR 0006) : `serve --boite`. Relaie des enveloppes
//! chiffrées sans les lire ; la clé de l'entreprise n'arrive jamais ici.
//! Elle ne vérifie aucune signature (elle ne voit pas le contenu) : ce sont
//! les téléphones qui vérifient à la réception.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use pointage_core::boite::{Boite, ENVELOPPE_MAX, ErreurBoite};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

type Etat = Arc<Boite>;

struct Erreur(StatusCode, &'static str);

impl From<ErreurBoite> for Erreur {
    fn from(e: ErreurBoite) -> Self {
        let code = match e {
            ErreurBoite::IdInvalide | ErreurBoite::EnveloppeInvalide => StatusCode::BAD_REQUEST,
            ErreurBoite::JetonRefuse => StatusCode::UNAUTHORIZED,
            ErreurBoite::Pleine => StatusCode::INSUFFICIENT_STORAGE,
            ErreurBoite::Interne => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Erreur(code, e.message())
    }
}

impl IntoResponse for Erreur {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "erreur": self.1 }))).into_response()
    }
}

fn jeton(h: &HeaderMap) -> Result<&str, Erreur> {
    h.get("x-pointage-jeton")
        .and_then(|v| v.to_str().ok())
        .ok_or(Erreur(StatusCode::UNAUTHORIZED, "jeton manquant"))
}

async fn deposer(
    State(b): State<Etat>,
    Path(id): Path<String>,
    h: HeaderMap,
    corps: Bytes,
) -> Result<Json<Value>, Erreur> {
    let rang = b.deposer(&id, jeton(&h)?, &corps)?;
    Ok(Json(json!({ "rang": rang })))
}

#[derive(Deserialize)]
struct Depuis {
    depuis: Option<i64>,
}

/// Les enveloppes sont rendues en hexadécimal (le nœud n'a pas de base64).
async fn lire(
    State(b): State<Etat>,
    Path(id): Path<String>,
    h: HeaderMap,
    Query(q): Query<Depuis>,
) -> Result<Json<Value>, Erreur> {
    let liste = b.lire(&id, jeton(&h)?, q.depuis.unwrap_or(0))?;
    let enveloppes: Vec<Value> = liste
        .into_iter()
        .map(|(rang, o)| json!({ "rang": rang, "enveloppe": pointage_core::boite::en_hex(&o) }))
        .collect();
    Ok(Json(json!({ "enveloppes": enveloppes })))
}

pub fn routes(boite: Boite) -> Router {
    Router::new()
        .route("/boite/{id}", get(lire).post(deposer))
        .layer(DefaultBodyLimit::max(ENVELOPPE_MAX))
        .with_state(Arc::new(boite))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointage_core::boite::{id_boite, jeton_boite, sceller};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Serveur réel sur 127.0.0.1, port libre : évite toute dépendance de test.
    async fn app() -> (String, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!(
            "pointage-boite-http-{}-{}",
            std::process::id(),
            pointage_core::journal::now_ms()
        ));
        std::fs::create_dir_all(&d).unwrap();
        let routes = routes(Boite::ouvrir(&d.join("boite.sqlite")).unwrap());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = l.local_addr().unwrap().to_string();
        tokio::spawn(async move { axum::serve(l, routes).await.unwrap() });
        (adresse, d)
    }

    /// Requête HTTP/1.1 minimale ; renvoie (statut, JSON de la réponse).
    async fn appel(
        adresse: &str,
        methode: &str,
        uri: &str,
        jeton: &str,
        corps: &[u8],
    ) -> (u16, Value) {
        let mut s = tokio::net::TcpStream::connect(adresse).await.unwrap();
        let tete = format!(
            "{methode} {uri} HTTP/1.1\r\nHost: x\r\nx-pointage-jeton: {jeton}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            corps.len()
        );
        s.write_all(tete.as_bytes()).await.unwrap();
        s.write_all(corps).await.unwrap();
        let mut rep = vec![];
        s.read_to_end(&mut rep).await.unwrap();
        let texte = String::from_utf8_lossy(&rep).into_owned();
        let statut = texte[9..12].parse().unwrap();
        let json = texte.split("\r\n\r\n").nth(1).unwrap_or("");
        (statut, serde_json::from_str(json).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn depot_lecture_jeton_et_id() {
        let (app, d) = app().await;
        let cle = [5u8; 32];
        let (id, jt) = (id_boite(&cle), jeton_boite(&cle));
        let env = sceller(&cle, 0, "c", "s").unwrap();
        let uri = format!("/boite/{id}");
        let (c, v) = appel(&app, "POST", &uri, &jt, &env).await;
        assert_eq!((c, v["rang"].as_i64().is_some()), (200, true));
        let rang = v["rang"].as_i64().unwrap();
        let (c, v) = appel(&app, "GET", &format!("{uri}?depuis=0"), &jt, b"").await;
        assert_eq!(c, 200);
        assert_eq!(v["enveloppes"][0]["rang"], rang);
        assert_eq!(
            v["enveloppes"][0]["enveloppe"],
            pointage_core::boite::en_hex(&env)
        );
        let (_, v) = appel(&app, "GET", &format!("{uri}?depuis={rang}"), &jt, b"").await;
        assert!(v["enveloppes"].as_array().unwrap().is_empty());

        let mauvais = jeton_boite(&[6u8; 32]);
        assert_eq!(appel(&app, "GET", &uri, &mauvais, b"").await.0, 401);
        assert_eq!(appel(&app, "POST", &uri, &mauvais, &env).await.0, 401);
        assert_eq!(
            appel(&app, "POST", "/boite/pas-un-id", &jt, &env).await.0,
            400
        );
        assert_eq!(appel(&app, "POST", &uri, &jt, b"x").await.0, 400);
        std::fs::remove_dir_all(d).unwrap();
    }
}
