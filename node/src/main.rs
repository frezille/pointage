//! Nœud d'entreprise « Pointage » — étape 0.
//!
//! Journal en ajout seul d'événements signés Ed25519, chaînés par auteur.
//! Le nœud ne modifie jamais un événement : il vérifie, horodate la réception
//! et stocke. Il sert aussi la PWA.

mod journal;

use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use journal::{Journal, now_ms};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Instant};
use tokio::sync::Mutex;
use tower_http::services::ServeDir;

type Etat = Arc<Mutex<Journal>>;

struct Erreur(StatusCode, String);
impl IntoResponse for Erreur {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "erreur": self.1 }))).into_response()
    }
}
fn err(code: StatusCode, msg: impl Into<String>) -> Erreur {
    Erreur(code, msg.into())
}

fn arg(args: &[String], nom: &str) -> Option<String> {
    args.iter()
        .position(|a| a == nom)
        .and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let donnees = PathBuf::from(arg(&args, "--donnees").unwrap_or_else(|| "./donnees".into()));
    std::fs::create_dir_all(&donnees).expect("création du dossier de données");
    let mut j = Journal::ouvrir(&donnees).expect("ouverture du journal");

    let commande = args
        .iter()
        .skip(1)
        .map(String::as_str)
        .find(|a| ["init", "invite", "verifier", "sauvegarde", "serve"].contains(a));
    match commande {
        Some("init") => {
            let nom = arg(&args, "--entreprise").expect("--entreprise \"Nom\" requis");
            match j.init_entreprise(&nom) {
                Ok(h) => println!(
                    "Entreprise « {nom} » créée (événement {h}).\nClé du nœud : {}",
                    j.cle_publique()
                ),
                Err(e) => eprintln!("Erreur : {e}"),
            }
        }
        Some("invite") => {
            let role = arg(&args, "--role").unwrap_or_else(|| "technicien".into());
            let heures: i64 = arg(&args, "--valide-heures")
                .and_then(|s| s.parse().ok())
                .unwrap_or(72);
            match j.creer_invitation(&role, heures) {
                Ok(code) => {
                    println!("Code d'invitation ({role}, valable {heures} h) : {code}");
                    if let Some(url) = arg(&args, "--url") {
                        println!("Lien : {}/#rejoindre={code}", url.trim_end_matches('/'));
                    }
                }
                Err(e) => eprintln!("Erreur : {e}"),
            }
        }
        Some("verifier") => match j.verifier_tout() {
            Ok(n) => println!("Journal intègre : {n} événements, signatures et chaînes valides."),
            Err(e) => {
                eprintln!("JOURNAL INCOHÉRENT : {e}");
                std::process::exit(1);
            }
        },
        Some("sauvegarde") => {
            let vers = PathBuf::from(arg(&args, "--vers").expect("--vers DOSSIER requis"));
            match j.sauvegarder(&vers) {
                Ok(f) => println!("Sauvegarde écrite : {f}"),
                Err(e) => {
                    eprintln!("Erreur : {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("serve") => {
            let adresse = arg(&args, "--adresse").unwrap_or_else(|| "127.0.0.1:8080".into());
            let web = arg(&args, "--web").unwrap_or_else(|| "./web".into());
            let etat: Etat = Arc::new(Mutex::new(j));
            let app = Router::new()
                .route("/api/info", get(info))
                .route("/api/adhesion", post(adhesion))
                .route("/api/evenements", post(publier).get(lire))
                .fallback_service(ServeDir::new(web))
                .layer(middleware::from_fn(journaliser))
                .with_state(etat);
            let l = tokio::net::TcpListener::bind(&adresse).await.expect("bind");
            log(format_args!("nœud en écoute sur http://{adresse}"));
            axum::serve(l, app).await.unwrap();
        }
        _ => {
            eprintln!(
                "Usage : pointage-noeud [--donnees DIR] <commande>\n\
                 \x20 init --entreprise \"Nom\"              crée l'entité entreprise (une fois)\n\
                 \x20 invite --role responsable|technicien [--valide-heures 72] [--url https://…]\n\
                 \x20 verifier                              revérifie tout le journal\n\
                 \x20 sauvegarde --vers DIR                 copie cohérente du journal + clé du nœud\n\
                 \x20 serve [--adresse 127.0.0.1:8080] [--web ./web]"
            );
            std::process::exit(2);
        }
    }
}

// ---------- logs de diagnostic ----------
// Anonymes : ni nom, ni code d'invitation, ni adresse IP, ni contenu d'événement.
// Une clé d'appareil n'apparaît que tronquée, assez pour suivre un appareil
// dans les logs sans l'identifier.

/// Les 8 premiers caractères d'une clé publique (ou « ? » si absente).
fn court(cle: &str) -> &str {
    let c = cle.get(..8).unwrap_or(cle);
    if c.is_empty() { "?" } else { c }
}

fn log(ligne: std::fmt::Arguments) {
    let t = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    println!("{t} {ligne}");
}

/// Une ligne par appel d'API, et par fichier statique en erreur. Le chemin seul :
/// la chaîne de requête et les en-têtes ne sont jamais journalisés.
async fn journaliser(req: Request, next: Next) -> Response {
    let methode = req.method().clone();
    let chemin = req.uri().path().to_string();
    let debut = Instant::now();
    let rep = next.run(req).await;
    let statut = rep.status();
    if chemin.starts_with("/api/") || statut.is_client_error() || statut.is_server_error() {
        let ms = debut.elapsed().as_millis();
        log(format_args!(
            "{methode} {chemin} {} {ms} ms",
            statut.as_u16()
        ));
    }
    rep
}

/// Auteur et numéro d'un événement, pour les logs, sans rien lire d'autre.
fn auteur_seq(charge: &str) -> (String, String) {
    let ev: Value = serde_json::from_str(charge).unwrap_or_default();
    let auteur = ev["auteur"].as_str().map(|a| court(a).to_string());
    (auteur.unwrap_or_else(|| "?".into()), ev["seq"].to_string())
}

/// Infos publiques : nom de l'entreprise et clé du nœud.
async fn info(State(e): State<Etat>) -> Result<Json<Value>, Erreur> {
    let j = e.lock().await;
    Ok(Json(json!({
        "entreprise": j.entreprise().map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?,
        "noeud": j.cle_publique(),
        "heure_noeud": now_ms(),
    })))
}

#[derive(Deserialize)]
struct Adhesion {
    code: String,
    cle: String,
    nom: String,
    /// Signature par la nouvelle clé de « adhesion:<code> » : preuve de possession.
    sig: String,
}

async fn adhesion(State(e): State<Etat>, Json(a): Json<Adhesion>) -> Result<Json<Value>, Erreur> {
    let mut j = e.lock().await;
    let msg = format!("adhesion:{}", a.code);
    let appareil = court(&a.cle);
    journal::verifier_sig(&a.cle, msg.as_bytes(), &a.sig).map_err(|x| {
        log(format_args!("adhésion refusée appareil={appareil} : {x}"));
        err(StatusCode::BAD_REQUEST, x)
    })?;
    let role = j
        .consommer_invitation(&a.code, &a.cle, a.nom.trim())
        .map_err(|x| {
            log(format_args!("adhésion refusée appareil={appareil} : {x}"));
            err(StatusCode::FORBIDDEN, x)
        })?;
    log(format_args!(
        "adhésion acceptée appareil={appareil} rôle={role}"
    ));
    Ok(Json(json!({ "role": role })))
}

#[derive(Deserialize)]
struct Envoi {
    /// Texte JSON exact qui a été signé (pas de canonicalisation à gérer).
    charge: String,
    sig: String,
}

/// Publie un lot d'événements, dans l'ordre. Idempotent : un événement déjà
/// connu est acquitté sans être réécrit.
async fn publier(
    State(e): State<Etat>,
    Json(lot): Json<Vec<Envoi>>,
) -> Result<Json<Value>, Erreur> {
    let mut j = e.lock().await;
    let mut acquis = vec![];
    let total = lot.len();
    for ev in lot {
        match j.ajouter(&ev.charge, &ev.sig) {
            Ok(r) => acquis.push(r),
            Err(x) => {
                let (auteur, seq) = auteur_seq(&ev.charge);
                log(format_args!(
                    "lot refusé appareil={auteur} seq={seq} ({}/{total} acquis) : {x}",
                    acquis.len()
                ));
                return Ok(Json(json!({ "acquis": acquis, "rejet": x })));
            }
        }
    }
    log(format_args!("lot reçu : {total} événement(s)"));
    Ok(Json(json!({ "acquis": acquis })))
}

#[derive(Deserialize)]
struct Depuis {
    depuis: Option<i64>,
}

/// Lecture du journal, réservée aux membres (requête signée).
async fn lire(
    State(e): State<Etat>,
    h: HeaderMap,
    Query(q): Query<Depuis>,
) -> Result<Json<Value>, Erreur> {
    let j = e.lock().await;
    let auth = h
        .get("x-pointage-auth")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "authentification manquante"))?;
    j.authentifier(auth, "GET /api/evenements").map_err(|x| {
        let appareil = court(auth.split('.').next().unwrap_or(""));
        log(format_args!("lecture refusée appareil={appareil} : {x}"));
        err(StatusCode::UNAUTHORIZED, x)
    })?;
    let evs = j
        .lire_depuis(q.depuis.unwrap_or(0))
        .map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?;
    Ok(Json(json!({ "evenements": evs, "heure_noeud": now_ms() })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn court_tronque_sans_paniquer() {
        assert_eq!(court("0123456789abcdef"), "01234567");
        assert_eq!(court("abc"), "abc");
        assert_eq!(court(""), "?");
        assert_eq!(court("éééééé"), "éééé");
    }

    #[test]
    fn auteur_seq_ne_lit_que_l_auteur_et_le_numero() {
        let c = r#"{"auteur":"0123456789abcdef","seq":4,"corps":{"nom":"x"}}"#;
        assert_eq!(auteur_seq(c), ("01234567".into(), "4".into()));
        assert_eq!(auteur_seq("pas du json"), ("?".into(), "null".into()));
    }
}
