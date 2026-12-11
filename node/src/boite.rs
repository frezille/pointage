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
use pointage_core::boite::{Boite, ENVELOPPE_MAX, ErreurBoite, en_hex};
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
        .map(|(rang, o)| json!({ "rang": rang, "enveloppe": en_hex(&o) }))
        .collect();
    Ok(Json(json!({ "enveloppes": enveloppes })))
}

async fn deposer_fichier(
    State(b): State<Etat>,
    Path((id, nom)): Path<(String, String)>,
    h: HeaderMap,
    corps: Bytes,
) -> Result<Json<Value>, Erreur> {
    b.deposer_fichier(&id, jeton(&h)?, &nom, &corps)?;
    Ok(Json(json!({ "ok": true })))
}

/// 404 tant que le fichier n'est pas déposé : le téléphone réessaiera.
async fn lire_fichier(
    State(b): State<Etat>,
    Path((id, nom)): Path<(String, String)>,
    h: HeaderMap,
) -> Result<Vec<u8>, Erreur> {
    b.lire_fichier(&id, jeton(&h)?, &nom)?
        .ok_or(Erreur(StatusCode::NOT_FOUND, "fichier absent"))
}

pub fn routes(boite: Boite) -> Router {
    Router::new()
        .route("/boite/{id}", get(lire).post(deposer))
        .route(
            "/boite/{id}/fichiers/{nom}",
            get(lire_fichier).put(deposer_fichier),
        )
        .layer(DefaultBodyLimit::max(ENVELOPPE_MAX))
        .with_state(Arc::new(boite))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointage_core::boite::{id_boite, jeton_boite, nom_fichier, sceller, sceller_fichier};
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

    /// Requête HTTP/1.1 minimale ; renvoie (statut, corps brut de la réponse).
    async fn appel_brut(
        adresse: &str,
        methode: &str,
        uri: &str,
        jeton: &str,
        corps: &[u8],
    ) -> (u16, Vec<u8>) {
        let mut s = tokio::net::TcpStream::connect(adresse).await.unwrap();
        let tete = format!(
            "{methode} {uri} HTTP/1.1\r\nHost: x\r\nx-pointage-jeton: {jeton}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            corps.len()
        );
        s.write_all(tete.as_bytes()).await.unwrap();
        s.write_all(corps).await.unwrap();
        let mut rep = vec![];
        s.read_to_end(&mut rep).await.unwrap();
        let statut = String::from_utf8_lossy(&rep[9..12]).parse().unwrap();
        let debut = rep.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        (statut, rep[debut..].to_vec())
    }

    /// Comme `appel_brut`, avec le corps lu comme du JSON.
    async fn appel(
        adresse: &str,
        methode: &str,
        uri: &str,
        jeton: &str,
        corps: &[u8],
    ) -> (u16, Value) {
        let (statut, rep) = appel_brut(adresse, methode, uri, jeton, corps).await;
        (statut, serde_json::from_slice(&rep).unwrap_or(Value::Null))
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

    #[tokio::test]
    async fn fichiers_depot_lecture_et_plafond() {
        let d = std::env::temp_dir().join(format!("pointage-boite-fich-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let b = Boite::ouvrir(&d.join("boite.sqlite"))
            .unwrap()
            .avec_plafond(200 * 1024);
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let app = l.local_addr().unwrap().to_string();
        let r = routes(b);
        tokio::spawn(async move { axum::serve(l, r).await.unwrap() });

        let cle = [5u8; 32];
        let (id, jt) = (id_boite(&cle), jeton_boite(&cle));
        let clair = b"photo".to_vec();
        let hash = pointage_core::journal::sha256_hex(&clair);
        let nom = nom_fichier(&cle, &hash);
        let env = sceller_fichier(&cle, 0, &id, &hash, &clair).unwrap();
        let uri = format!("/boite/{id}/fichiers/{nom}");

        assert_eq!(appel(&app, "GET", &uri, &jt, b"").await.0, 404);
        assert_eq!(appel(&app, "PUT", &uri, &jt, &env).await.0, 200);
        assert_eq!(
            appel(&app, "PUT", &uri, &jt, &env).await.0,
            200,
            "idempotent"
        );
        assert_eq!(
            appel_brut(&app, "GET", &uri, &jt, b"").await,
            (200, env.clone())
        );
        let mauvais = jeton_boite(&[6u8; 32]);
        assert_eq!(appel(&app, "GET", &uri, &mauvais, b"").await.0, 401);
        assert_eq!(appel(&app, "PUT", &uri, &mauvais, &env).await.0, 401);
        let u = format!("/boite/{id}/fichiers/../x");
        assert_eq!(appel(&app, "PUT", &u, &jt, &env).await.0, 404);
        let u = format!("/boite/{id}/fichiers/pas-un-nom");
        assert_eq!(appel(&app, "PUT", &u, &jt, &env).await.0, 400);
        assert_eq!(appel(&app, "PUT", &uri, &jt, b"x").await.0, 400);

        // Plafond : des fichiers distincts finissent par recevoir 507.
        let gros = vec![7u8; 60 * 1024];
        let mut refuse = false;
        for i in 0..10u8 {
            let h = pointage_core::journal::sha256_hex(&[i]);
            let e = sceller_fichier(&cle, 0, &id, &h, &gros).unwrap();
            let u = format!("/boite/{id}/fichiers/{}", nom_fichier(&cle, &h));
            if appel(&app, "PUT", &u, &jt, &e).await.0 == 507 {
                refuse = true;
                break;
            }
        }
        assert!(refuse, "le plafond doit finir par refuser");
        std::fs::remove_dir_all(d).unwrap();
    }
}
