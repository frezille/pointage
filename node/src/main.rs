//! Nœud d'entreprise « Pointage » — étape 0.
//!
//! Journal en ajout seul d'événements signés Ed25519, chaînés par auteur.
//! Le nœud ne modifie jamais un événement : il vérifie, horodate la réception
//! et stocke. Il sert aussi la PWA.

mod journal;

use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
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

/// Empreinte des fichiers de l'appli servis, calculée au démarrage. L'appli
/// ouverte la compare à chaque synchro et se recharge quand elle change.
static VERSION_APPLI: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Hache noms et contenus de tous les fichiers du dossier, dans un ordre stable.
fn empreinte_dossier(dossier: &std::path::Path) -> String {
    let mut fichiers = vec![];
    let mut a_voir = vec![dossier.to_path_buf()];
    while let Some(d) = a_voir.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                a_voir.push(p)
            } else {
                fichiers.push(p)
            }
        }
    }
    fichiers.sort();
    let mut tout = vec![];
    for f in fichiers {
        tout.extend(
            f.strip_prefix(dossier)
                .unwrap_or(&f)
                .to_string_lossy()
                .as_bytes(),
        );
        tout.push(0);
        tout.extend(std::fs::read(&f).unwrap_or_default());
        tout.push(0);
    }
    journal::sha256_hex(&tout)[..12].to_string()
}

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
                        let id = j.id_entreprise().ok().flatten().unwrap_or_default();
                        let lien = lien_invitation(
                            url.trim_end_matches('/'),
                            &code,
                            &id,
                            &j.cle_publique(),
                        );
                        println!("Lien : {lien}");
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
            let version =
                VERSION_APPLI.get_or_init(|| empreinte_dossier(std::path::Path::new(&web)));
            log(format_args!("version de l'appli : {version}"));
            if let Ok(Some(code)) = j.code_installation() {
                // Seul secret jamais anonymisé : il faut pouvoir le lire pour installer.
                log(format_args!(
                    "nœud vierge : code d'installation {code} (à saisir dans l'appli, « Créer le nœud »)"
                ));
            }
            let etat: Etat = Arc::new(Mutex::new(j));
            let app = Router::new()
                .route("/api/info", get(info))
                .route("/api/adhesion", post(adhesion))
                .route("/api/installation", post(installation))
                .route("/api/invitations", post(inviter))
                .route("/api/evenements", post(publier).get(lire))
                .fallback_service(ServeDir::new(web))
                .layer(middleware::from_fn(revalider_coquille))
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

/// Fichiers de l'appli : « no-cache » oblige le navigateur et tout proxy
/// devant le nœud à revalider (ETag) à chaque fois. Sans cela, un cache
/// intermédiaire peut servir l'ancienne appli des heures après une mise à jour.
async fn revalider_coquille(req: Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let mut rep = next.run(req).await;
    if !api {
        rep.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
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
    let entreprise = j
        .entreprise()
        .map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?;
    Ok(Json(json!({
        "entreprise": entreprise,
        "installe": entreprise.is_some(),
        "id_entreprise": j.id_entreprise().map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?,
        "noeud": j.cle_publique(),
        "version_appli": VERSION_APPLI.get(),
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
struct Installation {
    code: String,
    entreprise: String,
    cle: String,
    nom: String,
    /// Signature par la clé de l'appareil de « installation:<code> ».
    sig: String,
}

/// Crée l'entreprise sur un nœud vierge ; l'appareil devient responsable.
async fn installation(
    State(e): State<Etat>,
    Json(a): Json<Installation>,
) -> Result<Json<Value>, Erreur> {
    let mut j = e.lock().await;
    let appareil = court(&a.cle);
    let msg = format!("installation:{}", a.code.trim().to_uppercase());
    journal::verifier_sig(&a.cle, msg.as_bytes(), &a.sig).map_err(|x| {
        log(format_args!(
            "installation refusée appareil={appareil} : {x}"
        ));
        err(StatusCode::BAD_REQUEST, x)
    })?;
    j.installer(&a.code, &a.entreprise, &a.cle, &a.nom)
        .map_err(|x| {
            log(format_args!(
                "installation refusée appareil={appareil} : {x}"
            ));
            err(StatusCode::FORBIDDEN, x)
        })?;
    log(format_args!(
        "installation faite, responsable appareil={appareil}"
    ));
    Ok(Json(json!({ "role": "responsable" })))
}

#[derive(Deserialize)]
struct DemandeInvitation {
    role: String,
    /// Adresse publique de l'appli, telle que le téléphone du responsable la voit.
    url: String,
}

/// Une adresse d'appli acceptable dans un lien d'invitation : HTTPS, ou local pour le dev.
fn url_appli_valide(url: &str) -> bool {
    let local = url.starts_with("http://localhost") || url.starts_with("http://127.0.0.1");
    (url.starts_with("https://") || local)
        && url.len() <= 200
        && !url.contains(['#', '?', ' ', '"', '<', '>'])
}

/// Lien d'invitation, format v1 (ADR 0001) : l'adresse n'est qu'un moyen de joindre
/// un pair ; ce qui identifie l'invitation est dans le fragment (jamais envoyé au serveur).
fn lien_invitation(url: &str, code: &str, id_entreprise: &str, cle_noeud: &str) -> String {
    format!("{url}/#rejoindre={code}&e={id_entreprise}&n={cle_noeud}&v=1")
}

/// Invitation créée depuis l'appli par un responsable : code, lien et QR du lien.
async fn inviter(
    State(e): State<Etat>,
    h: HeaderMap,
    Json(d): Json<DemandeInvitation>,
) -> Result<Json<Value>, Erreur> {
    let mut j = e.lock().await;
    let auth = h
        .get("x-pointage-auth")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "authentification manquante"))?;
    let cle = j
        .authentifier_unique(auth, &format!("POST /api/invitations {}", d.role))
        .map_err(|x| err(StatusCode::UNAUTHORIZED, x))?;
    if j.role(&cle).ok().flatten().as_deref() != Some("responsable") {
        return Err(err(StatusCode::FORBIDDEN, "réservé au responsable"));
    }
    let url = d.url.trim_end_matches('/');
    if !url_appli_valide(url) {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "adresse de l'appli invalide (HTTPS requis)",
        ));
    }
    const HEURES: i64 = 72;
    let code = j
        .creer_invitation(&d.role, HEURES)
        .map_err(|x| err(StatusCode::BAD_REQUEST, x))?;
    let id = j
        .id_entreprise()
        .ok()
        .flatten()
        .ok_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "entreprise absente"))?;
    let lien = lien_invitation(url, &code, &id, &j.cle_publique());
    let qr = qrcode::QrCode::new(lien.as_bytes())
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "QR impossible"))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .build();
    log(format_args!(
        "invitation créée par appareil={} rôle={}",
        court(&cle),
        d.role
    ));
    Ok(Json(
        json!({ "code": code, "lien": lien, "valide_heures": HEURES, "qr_svg": qr }),
    ))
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
    fn url_appli_https_ou_locale_seulement() {
        assert!(url_appli_valide("https://pointage.exemple.fr"));
        assert!(url_appli_valide("http://localhost:8080"));
        assert!(!url_appli_valide("http://192.0.2.10:8080"));
        assert!(!url_appli_valide("https://exemple.fr/#rejoindre=X"));
        assert!(!url_appli_valide("javascript:alert(1)"));
    }

    #[test]
    fn lien_invitation_porte_entreprise_et_noeud_dans_le_fragment() {
        let l = lien_invitation("https://pointage.exemple.fr", "AAAA-BBBB-CCCC", "e1", "n1");
        assert_eq!(
            l,
            "https://pointage.exemple.fr/#rejoindre=AAAA-BBBB-CCCC&e=e1&n=n1&v=1"
        );
    }

    #[test]
    fn empreinte_change_avec_le_contenu() {
        let d = std::env::temp_dir().join(format!("pointage-empreinte-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sous")).unwrap();
        std::fs::write(d.join("a.js"), "1").unwrap();
        std::fs::write(d.join("sous/b.css"), "x").unwrap();
        let avant = empreinte_dossier(&d);
        assert_eq!(avant, empreinte_dossier(&d), "stable");
        std::fs::write(d.join("sous/b.css"), "y").unwrap();
        assert_ne!(avant, empreinte_dossier(&d));
        std::fs::remove_dir_all(&d).unwrap();
    }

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
