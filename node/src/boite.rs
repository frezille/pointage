//! Boîte aux lettres (ADR 0006) : `serve --boite`. Relaie des enveloppes
//! chiffrées sans les lire ; la clé de l'entreprise n'arrive jamais ici.
//! Elle ne vérifie aucune signature (elle ne voit pas le contenu) : ce sont
//! les téléphones qui vérifient à la réception.

use crate::reveil::{Reveil, abonnement_valide};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use pointage_core::boite::{Abonnement, Boite, ENVELOPPE_MAX, ErreurBoite, en_hex};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

struct Contexte {
    boite: Arc<Boite>,
    reveil: Arc<Reveil>,
}

type Etat = Arc<Contexte>;

struct Erreur(StatusCode, &'static str);

impl From<ErreurBoite> for Erreur {
    fn from(e: ErreurBoite) -> Self {
        let code = match e {
            ErreurBoite::IdInvalide
            | ErreurBoite::EnveloppeInvalide
            | ErreurBoite::AbonnementInvalide => StatusCode::BAD_REQUEST,
            ErreurBoite::TropDAbonnements => StatusCode::TOO_MANY_REQUESTS,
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
    State(e): State<Etat>,
    Path(id): Path<String>,
    h: HeaderMap,
    corps: Bytes,
) -> Result<Json<Value>, Erreur> {
    let rang = e.boite.deposer(&id, jeton(&h)?, &corps)?;
    // Après le dépôt seulement : le téléphone réveillé doit trouver l'enveloppe.
    e.reveil.signaler(&e.boite, &id);
    Ok(Json(json!({ "rang": rang })))
}

#[derive(Deserialize)]
struct Depuis {
    depuis: Option<i64>,
}

/// Les enveloppes sont rendues en hexadécimal (le nœud n'a pas de base64).
async fn lire(
    State(e): State<Etat>,
    Path(id): Path<String>,
    h: HeaderMap,
    Query(q): Query<Depuis>,
) -> Result<Json<Value>, Erreur> {
    let liste = e.boite.lire(&id, jeton(&h)?, q.depuis.unwrap_or(0))?;
    let enveloppes: Vec<Value> = liste
        .into_iter()
        .map(|(rang, o)| json!({ "rang": rang, "enveloppe": en_hex(&o) }))
        .collect();
    Ok(Json(json!({ "enveloppes": enveloppes })))
}

async fn deposer_fichier(
    State(e): State<Etat>,
    Path((id, nom)): Path<(String, String)>,
    h: HeaderMap,
    corps: Bytes,
) -> Result<Json<Value>, Erreur> {
    e.boite.deposer_fichier(&id, jeton(&h)?, &nom, &corps)?;
    Ok(Json(json!({ "ok": true })))
}

/// 404 tant que le fichier n'est pas déposé : le téléphone réessaiera.
async fn lire_fichier(
    State(e): State<Etat>,
    Path((id, nom)): Path<(String, String)>,
    h: HeaderMap,
) -> Result<Vec<u8>, Erreur> {
    e.boite
        .lire_fichier(&id, jeton(&h)?, &nom)?
        .ok_or(Erreur(StatusCode::NOT_FOUND, "fichier absent"))
}

#[derive(Deserialize)]
struct CorpsAbonnement {
    endpoint: String,
    p256dh: String,
    auth: String,
}

/// Clé publique VAPID, publique : le téléphone la donne à son distributeur.
async fn vapid(State(e): State<Etat>) -> Json<Value> {
    Json(json!({ "cle": e.reveil.cle_publique() }))
}

/// Abonne un téléphone aux réveils. La destination est validée avant tout
/// stockage : le nœud posterait sinon vers n'importe quelle adresse (SSRF).
async fn abonner(
    State(e): State<Etat>,
    Path(id): Path<String>,
    h: HeaderMap,
    corps: Bytes,
) -> Result<Json<Value>, Erreur> {
    let jeton = jeton(&h)?;
    let c: CorpsAbonnement = serde_json::from_slice(&corps)
        .map_err(|_| Erreur(StatusCode::BAD_REQUEST, "abonnement invalide"))?;
    if !abonnement_valide(&c.endpoint, &c.p256dh, &c.auth) {
        return Err(ErreurBoite::AbonnementInvalide.into());
    }
    let a = Abonnement {
        rang: 0,
        endpoint: c.endpoint,
        p256dh: c.p256dh,
        auth: c.auth,
    };
    e.boite.abonner(&id, jeton, &a)?;
    Ok(Json(json!({ "ok": true })))
}

pub fn routes(boite: Arc<Boite>, reveil: Arc<Reveil>) -> Router {
    Router::new()
        .route("/boite/vapid", get(vapid))
        .route("/boite/{id}", get(lire).post(deposer))
        .route("/boite/{id}/abonnements", post(abonner))
        .route(
            "/boite/{id}/fichiers/{nom}",
            get(lire_fichier).put(deposer_fichier),
        )
        .layer(DefaultBodyLimit::max(ENVELOPPE_MAX))
        .with_state(Arc::new(Contexte { boite, reveil }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointage_core::boite::{id_boite, jeton_boite, nom_fichier, sceller, sceller_fichier};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Un dossier distinct par test, même quand ils démarrent dans la même milliseconde.
    static COMPTEUR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// Serveur réel sur 127.0.0.1, port libre : évite toute dépendance de test.
    async fn app() -> (String, std::path::PathBuf) {
        let (adresse, d, _) = app_complete().await;
        (adresse, d)
    }

    fn reveil_de_test() -> Arc<Reveil> {
        use web_push_native::jwt_simple::algorithms::ES256KeyPair;
        Arc::new(Reveil::nouveau(
            ES256KeyPair::generate(),
            "mailto:admin@exemple.fr".into(),
        ))
    }

    async fn app_complete() -> (String, std::path::PathBuf, Arc<Boite>) {
        let d = std::env::temp_dir().join(format!(
            "pointage-boite-http-{}-{}",
            std::process::id(),
            COMPTEUR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        let boite = Arc::new(Boite::ouvrir(&d.join("boite.sqlite")).unwrap());
        let routes = routes(Arc::clone(&boite), reveil_de_test());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = l.local_addr().unwrap().to_string();
        tokio::spawn(async move { axum::serve(l, routes).await.unwrap() });
        (adresse, d, boite)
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
        let r = routes(Arc::new(b), reveil_de_test());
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

    fn cles_telephone() -> (web_push_native::p256::SecretKey, String, String) {
        use web_push_native::p256::elliptic_curve::Generate;
        let tel = web_push_native::p256::SecretKey::generate();
        let p256dh = crate::reveil::base64url(&tel.public_key().to_sec1_bytes());
        (tel, p256dh, crate::reveil::base64url(&[7u8; 16]))
    }

    fn corps_abo(endpoint: &str, p256dh: &str, auth: &str) -> Vec<u8> {
        json!({ "endpoint": endpoint, "p256dh": p256dh, "auth": auth })
            .to_string()
            .into_bytes()
    }

    #[tokio::test]
    async fn abonnements_jeton_https_hotes_prives_et_limite() {
        let (app, d) = app().await;
        let cle = [5u8; 32];
        let (id, jt) = (id_boite(&cle), jeton_boite(&cle));
        let uri = format!("/boite/{id}/abonnements");
        let (_, p, a) = cles_telephone();
        let bon = corps_abo("https://ntfy.exemple.fr/up1", &p, &a);

        let (c, v) = appel(&app, "GET", "/boite/vapid", "", b"").await;
        assert_eq!(
            (c, v["cle"].as_str().map(str::len)),
            (200, Some(87)),
            "clé publique, sans jeton"
        );

        assert_eq!(
            appel(&app, "POST", &uri, "", &bon).await.0,
            401,
            "jeton manquant"
        );
        let mauvais = jeton_boite(&[6u8; 32]);
        assert_eq!(appel(&app, "POST", &uri, &jt, &bon).await.0, 200);
        assert_eq!(appel(&app, "POST", &uri, &mauvais, &bon).await.0, 401);
        assert_eq!(
            appel(&app, "POST", &uri, &jt, &bon).await.0,
            200,
            "réabonnement"
        );
        assert_eq!(
            appel(&app, "POST", &uri, &mauvais, &bon).await.0,
            401,
            "boîte déjà fixée"
        );

        for ko in [
            "http://ntfy.exemple.fr/up",
            "https://127.0.0.1/up",
            "https://10.1.2.3/up",
            "https://169.254.169.254/up",
            "https://localhost/up",
            "https://[::1]/up",
        ] {
            let c = appel(&app, "POST", &uri, &jt, &corps_abo(ko, &p, &a))
                .await
                .0;
            assert_eq!(c, 400, "{ko}");
        }
        assert_eq!(
            appel(
                &app,
                "POST",
                &uri,
                &jt,
                &corps_abo("https://x.exemple.fr/", "AAAA", &a)
            )
            .await
            .0,
            400,
            "clé invalide"
        );
        assert_eq!(
            appel(
                &app,
                "POST",
                &uri,
                &jt,
                &corps_abo("https://x.exemple.fr/", &p, "AAAA")
            )
            .await
            .0,
            400,
            "auth invalide"
        );
        assert_eq!(appel(&app, "POST", &uri, &jt, b"pas du json").await.0, 400);

        // 1 abonnement actif : 49 de plus passent, le 51e est refusé.
        for i in 0..49 {
            let c = corps_abo(&format!("https://ntfy.exemple.fr/up-{i}"), &p, &a);
            assert_eq!(appel(&app, "POST", &uri, &jt, &c).await.0, 200, "{i}");
        }
        let c = corps_abo("https://ntfy.exemple.fr/de-trop", &p, &a);
        assert_eq!(appel(&app, "POST", &uri, &jt, &c).await.0, 429);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Faux distributeur sur 127.0.0.1 : lit une requête, répond `statut`,
    /// et renvoie (en-têtes en minuscules, corps).
    async fn faux_endpoint(statut: u16) -> (String, tokio::task::JoinHandle<(String, Vec<u8>)>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/up", l.local_addr().unwrap());
        let tache = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut tampon = vec![];
            let (tete, debut) = loop {
                let mut bloc = [0u8; 4096];
                let n = s.read(&mut bloc).await.unwrap();
                tampon.extend_from_slice(&bloc[..n]);
                if let Some(p) = tampon.windows(4).position(|w| w == b"\r\n\r\n") {
                    break (String::from_utf8_lossy(&tampon[..p]).to_lowercase(), p + 4);
                }
            };
            let longueur: usize = tete
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            while tampon.len() < debut + longueur {
                let mut bloc = [0u8; 4096];
                let n = s.read(&mut bloc).await.unwrap();
                tampon.extend_from_slice(&bloc[..n]);
            }
            let rep =
                format!("HTTP/1.1 {statut} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            s.write_all(rep.as_bytes()).await.unwrap();
            (tete, tampon[debut..debut + longueur].to_vec())
        });
        (url, tache)
    }

    #[tokio::test]
    async fn depot_reveille_le_telephone_et_410_retire_l_abonnement() {
        let (app, d, boite) = app_complete().await;
        let cle = [5u8; 32];
        let (id, jt) = (id_boite(&cle), jeton_boite(&cle));
        let (tel, p, a) = cles_telephone();
        let (url, tache) = faux_endpoint(410).await;
        let c = corps_abo(&url, &p, &a);
        assert_eq!(
            appel(&app, "POST", &format!("/boite/{id}/abonnements"), &jt, &c)
                .await
                .0,
            200
        );
        assert_eq!(boite.abonnements_actifs(&id).unwrap().len(), 1);

        let env = sceller(&cle, 0, "c", "s").unwrap();
        assert_eq!(
            appel(&app, "POST", &format!("/boite/{id}"), &jt, &env)
                .await
                .0,
            200
        );

        let (tete, corps) = tokio::time::timeout(std::time::Duration::from_secs(10), tache)
            .await
            .expect("le faux endpoint doit être appelé")
            .unwrap();
        assert!(tete.starts_with("post /up "), "{tete}");
        assert!(tete.contains("ttl: 86400"), "{tete}");
        assert!(tete.contains("urgency: high"), "{tete}");
        assert!(tete.contains("content-encoding: aes128gcm"), "{tete}");
        assert!(tete.contains("authorization: vapid t="), "{tete}");
        let clair = web_push_native::decrypt(corps, &tel, &[7u8; 16]).unwrap();
        assert_eq!(clair, b"1", "aucun contenu utile");

        // 410 : l'abonnement est marqué retiré (attente de la tâche de fond).
        for _ in 0..50 {
            if boite.abonnements_actifs(&id).unwrap().is_empty() {
                std::fs::remove_dir_all(d).unwrap();
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("abonnement non retiré après un 410");
    }
}
