//! Boîte aux lettres (ADR 0006) : `serve --boite`. Relaie des enveloppes
//! chiffrées sans les lire ; la clé de l'entreprise n'arrive jamais ici.
//! Elle ne vérifie aucune signature (elle ne voit pas le contenu) : ce sont
//! les téléphones qui vérifient à la réception.

use crate::metriques::METRIQUES;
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
use std::sync::atomic::Ordering;

/// Durée de vie par défaut des fichiers de la boîte, en jours (ADR 0015).
pub const FICHIERS_JOURS_DEFAUT: u64 = 30;

/// Purge les fichiers plus vieux que `jours`, au démarrage puis toutes les heures.
pub async fn purger_regulierement(boite: Arc<Boite>, jours: u64) {
    let duree_ms = (jours * 86_400_000) as i64;
    let mut h = tokio::time::interval(std::time::Duration::from_secs(3600));
    loop {
        h.tick().await;
        let b = Arc::clone(&boite);
        let avant = pointage_core::journal::now_ms() - duree_ms;
        match tokio::task::spawn_blocking(move || b.purger_fichiers(avant)).await {
            Ok(Ok(n)) => {
                METRIQUES
                    .fichiers_purges
                    .fetch_add(n as u64, Ordering::Relaxed);
                METRIQUES
                    .derniere_purge_ms
                    .store(pointage_core::journal::now_ms(), Ordering::Relaxed);
                if n > 0 {
                    crate::log(format_args!("boîte : {n} fichier(s) expiré(s) purgé(s)"));
                }
            }
            _ => crate::log(format_args!("boîte : purge des fichiers en échec")),
        }
    }
}

/// Attente longue : au plus ce temps, puis le téléphone repose la question.
const DELAI_ATTENTE: std::time::Duration = std::time::Duration::from_secs(50);
/// Attentes simultanées, toutes boîtes confondues (au-delà : 429).
const ATTENTES_MAX: usize = 200;

/// Requêtes en attente, par boîte : (réveil, nombre d'attentes). L'entrée
/// disparaît quand plus personne n'attend, la table ne grossit donc pas.
#[derive(Default)]
struct Attentes {
    salles: std::sync::Mutex<std::collections::HashMap<String, (Arc<tokio::sync::Notify>, usize)>>,
}

impl Attentes {
    fn salles(
        &self,
    ) -> std::sync::MutexGuard<
        '_,
        std::collections::HashMap<String, (Arc<tokio::sync::Notify>, usize)>,
    > {
        self.salles.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Prend une place d'attente ; None si la limite globale est atteinte.
    fn entrer(&self, id: &str) -> Option<Place<'_>> {
        let mut s = self.salles();
        if s.values().map(|v| v.1).sum::<usize>() >= ATTENTES_MAX {
            return None;
        }
        let v = s
            .entry(id.to_string())
            .or_insert_with(|| (Arc::new(tokio::sync::Notify::new()), 0));
        v.1 += 1;
        METRIQUES.attentes_en_cours.fetch_add(1, Ordering::Relaxed);
        Some(Place {
            attentes: self,
            id: id.to_string(),
            notify: Arc::clone(&v.0),
        })
    }

    fn reveiller(&self, id: &str) {
        if let Some(v) = self.salles().get(id) {
            v.0.notify_waiters();
        }
    }
}

/// Une place d'attente ; la rendre (Drop) retire l'entrée quand elle est vide.
struct Place<'a> {
    attentes: &'a Attentes,
    id: String,
    notify: Arc<tokio::sync::Notify>,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        METRIQUES.attentes_en_cours.fetch_sub(1, Ordering::Relaxed);
        let mut s = self.attentes.salles();
        if let Some(v) = s.get_mut(&self.id) {
            v.1 -= 1;
            if v.1 == 0 {
                s.remove(&self.id);
            }
        }
    }
}

struct Contexte {
    boite: Arc<Boite>,
    reveil: Arc<Reveil>,
    attentes: Attentes,
    delai: std::time::Duration,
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
            ErreurBoite::Pleine | ErreurBoite::TropDeBoites => StatusCode::INSUFFICIENT_STORAGE,
            ErreurBoite::FichierExpire => StatusCode::GONE,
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
    e.attentes.reveiller(&id);
    Ok(Json(json!({ "rang": rang })))
}

/// Rend le dernier rang tout de suite s'il dépasse `depuis`, sinon attend le
/// prochain dépôt (ou la fin du délai) et rend le rang alors connu.
async fn attendre(
    State(e): State<Etat>,
    Path(id): Path<String>,
    h: HeaderMap,
    Query(q): Query<Depuis>,
) -> Result<Json<Value>, Erreur> {
    let jeton = jeton(&h)?;
    let depuis = q.depuis.unwrap_or(0);
    let rang = e.boite.dernier_rang(&id, jeton)?;
    if rang > depuis {
        return Ok(Json(json!({ "rang": rang })));
    }
    let place = e
        .attentes
        .entrer(&id)
        .ok_or(Erreur(StatusCode::TOO_MANY_REQUESTS, "trop d'attentes"))?;
    // S'abonner avant de relire le rang : un dépôt entre les deux n'est pas perdu.
    let reveil = place.notify.notified();
    tokio::pin!(reveil);
    reveil.as_mut().enable();
    let rang = e.boite.dernier_rang(&id, jeton)?;
    if rang > depuis {
        return Ok(Json(json!({ "rang": rang })));
    }
    let _ = tokio::time::timeout(e.delai, reveil).await;
    Ok(Json(json!({ "rang": e.boite.dernier_rang(&id, jeton)? })))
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
/// 410 s'il a été purgé (ADR 0015) : le téléphone le demandera ailleurs.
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
    routes_avec_delai(boite, reveil, DELAI_ATTENTE)
}

fn routes_avec_delai(boite: Arc<Boite>, reveil: Arc<Reveil>, delai: std::time::Duration) -> Router {
    Router::new()
        .route("/boite/vapid", get(vapid))
        .route("/boite/{id}", get(lire).post(deposer))
        .route("/boite/{id}/attendre", get(attendre))
        .route("/boite/{id}/abonnements", post(abonner))
        .route(
            "/boite/{id}/fichiers/{nom}",
            get(lire_fichier).put(deposer_fichier),
        )
        .layer(DefaultBodyLimit::max(ENVELOPPE_MAX))
        .with_state(Arc::new(Contexte {
            boite,
            reveil,
            attentes: Attentes::default(),
            delai,
        }))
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
        app_delai(DELAI_ATTENTE).await
    }

    async fn app_delai(delai: std::time::Duration) -> (String, std::path::PathBuf, Arc<Boite>) {
        let d = std::env::temp_dir().join(format!(
            "pointage-boite-http-{}-{}",
            std::process::id(),
            COMPTEUR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        let boite = Arc::new(Boite::ouvrir(&d.join("boite.sqlite")).unwrap());
        let routes = routes_avec_delai(Arc::clone(&boite), reveil_de_test(), delai);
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
        let env = sceller(&cle, 0, &id_boite(&cle), "c", "s").unwrap();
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
    async fn attendre_immediat_reveil_delai_et_jeton() {
        let (app, d, boite) = app_delai(std::time::Duration::from_millis(300)).await;
        let cle = [8u8; 32];
        let (id, jt) = (id_boite(&cle), jeton_boite(&cle));
        let env = sceller(&cle, 0, &id_boite(&cle), "c", "s").unwrap();
        let rang = boite.deposer(&id, &jt, &env).unwrap();
        let uri = format!("/boite/{id}/attendre");
        // Nouveau rang : réponse tout de suite.
        let (c, v) = appel(&app, "GET", &format!("{uri}?depuis=0"), &jt, b"").await;
        assert_eq!((c, v["rang"].as_i64()), (200, Some(rang)));
        // Délai écoulé : rang inchangé.
        let (c, v) = appel(&app, "GET", &format!("{uri}?depuis={rang}"), &jt, b"").await;
        assert_eq!((c, v["rang"].as_i64()), (200, Some(rang)));
        // Mauvais jeton.
        let mauvais = jeton_boite(&[9u8; 32]);
        assert_eq!(
            appel(&app, "GET", &format!("{uri}?depuis=0"), &mauvais, b"")
                .await
                .0,
            401
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[tokio::test]
    async fn attendre_est_reveille_par_un_depot() {
        let (app, d, _) = app_delai(std::time::Duration::from_secs(20)).await;
        let cle = [7u8; 32];
        let (id, jt) = (id_boite(&cle), jeton_boite(&cle));
        let env = sceller(&cle, 0, &id_boite(&cle), "c", "s").unwrap();
        let (a, u, j) = (
            app.clone(),
            format!("/boite/{id}/attendre?depuis=0"),
            jt.clone(),
        );
        let attente = tokio::spawn(async move { appel(&a, "GET", &u, &j, b"").await });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let (_, v) = appel(&app, "POST", &format!("/boite/{id}"), &jt, &env).await;
        let rang = v["rang"].as_i64().unwrap();
        let debut = std::time::Instant::now();
        let (c, v) = attente.await.unwrap();
        assert_eq!((c, v["rang"].as_i64()), (200, Some(rang)));
        assert!(debut.elapsed() < std::time::Duration::from_secs(5));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[tokio::test]
    async fn fichier_purge_repond_410_et_les_metriques_ne_voient_que_le_modele() {
        let (app, d, boite) = app_complete().await;
        let routes = routes(Arc::clone(&boite), reveil_de_test())
            .layer(axum::middleware::from_fn(crate::metriques::mesurer));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mesuree = l.local_addr().unwrap().to_string();
        tokio::spawn(async move { axum::serve(l, routes).await.unwrap() });
        let cle = [9u8; 32];
        let (id, jt) = (id_boite(&cle), jeton_boite(&cle));
        let hash = pointage_core::journal::sha256_hex(b"photo");
        let uri = format!("/boite/{id}/fichiers/{}", nom_fichier(&cle, &hash));
        let env = sceller_fichier(&cle, 0, &id, &hash, b"photo").unwrap();
        assert_eq!(appel(&app, "PUT", &uri, &jt, &env).await.0, 200);
        boite
            .purger_fichiers(pointage_core::journal::now_ms() + 1)
            .unwrap();
        assert_eq!(
            appel(&app, "GET", &uri, &jt, b"").await,
            (410, json!({"erreur": "fichier expiré"}))
        );
        assert_eq!(appel(&mesuree, "GET", &uri, &jt, b"").await.0, 410);
        let t = crate::metriques::METRIQUES.rendre("");
        assert!(t.contains("route=\"GET /boite/{id}/fichiers/{nom}\",statut=\"4xx\""));
        assert!(
            !t.contains(&id),
            "jamais d'identifiant de boîte dans les métriques"
        );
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

        let env = sceller(&cle, 0, &id_boite(&cle), "c", "s").unwrap();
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
