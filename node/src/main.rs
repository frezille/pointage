//! Nœud d'entreprise « Pointage » — étape 0.
//!
//! Journal en ajout seul d'événements signés Ed25519, chaînés par auteur.
//! Le nœud ne modifie jamais un événement : il vérifie, horodate la réception
//! et stocke. Il sert aussi la PWA.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use pointage_core::journal::{self, Journal, PHOTO_TAILLE_MAX, hash_valide, now_ms};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Instant};
use tokio::sync::Mutex;
use tower_http::services::ServeDir;

mod boite;
mod console;
mod console_api;
mod limite;
mod metriques;
mod rejeu;
mod reveil;

use rejeu::AuthentifierUneFois;

type Etat = Arc<Mutex<Journal>>;

/// Empreinte des fichiers de l'appli servis, calculée au démarrage. L'appli
/// ouverte la compare à chaque synchro et se recharge quand elle change.
static VERSION_APPLI: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Code d'invitation « noeud » (POINTAGE_INVITATION) : un nœud vierge s'en sert
/// pour rejoindre l'entreprise dont la genèse lui parvient avec cette invitation.
/// Dossier des fichiers joints (<donnees>/fichiers), fixé au démarrage de `serve`.
static DOSSIER_FICHIERS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

static INVITATION_NOEUD: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Heure de démarrage de `serve` : ouvre la fenêtre de rattachement par QR (ADR 0010).
static DEMARRAGE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();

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
    // Boîte aux lettres (ADR 0006) : ni journal ni clé de nœud, juste des octets chiffrés.
    if args.iter().any(|a| a == "serve") && args.iter().any(|a| a == "--boite") {
        return servir_boite(&donnees, arg(&args, "--adresse")).await;
    }
    let j = Journal::ouvrir(&donnees).expect("ouverture du journal");

    let commande = args
        .iter()
        .skip(1)
        .map(String::as_str)
        .find(|a| ["verifier", "sauvegarde", "serve"].contains(a));
    match commande {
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
            let fichiers = donnees.join("fichiers");
            std::fs::create_dir_all(&fichiers).expect("création du dossier des fichiers");
            let _ = DOSSIER_FICHIERS.set(fichiers);
            let _ = DEMARRAGE.set(now_ms());
            annoncer_rattachement(&j);
            let etat: Etat = Arc::new(Mutex::new(j));
            let app = Router::new()
                .route("/api/info", get(info))
                .route("/api/qr", post(qr))
                .route("/api/evenements", post(publier).get(lire))
                .route("/api/evenements/canal/{canal}", get(lire_canal))
                .route("/api/fichiers/manquants", get(fichiers_manquants))
                .route(
                    "/api/fichiers/{hash}",
                    get(lire_fichier)
                        .put(deposer_fichier)
                        .layer(DefaultBodyLimit::max(PHOTO_TAILLE_MAX as usize)),
                )
                .merge(console_api::routes())
                .fallback_service(ServeDir::new(web))
                .layer(middleware::from_fn(revalider_coquille))
                .layer(middleware::from_fn(entetes_securite))
                .layer(middleware::from_fn(limite::limiter))
                .layer(middleware::from_fn(journaliser))
                .layer(middleware::from_fn(metriques::mesurer))
                .with_state(etat);
            if let Some(a) = adresse_metriques() {
                tokio::spawn(metriques::servir(a, Arc::new(String::new)));
            }
            let l = tokio::net::TcpListener::bind(&adresse).await.expect("bind");
            log(format_args!("nœud en écoute sur http://{adresse}"));
            axum::serve(l, app).await.unwrap();
        }
        _ => {
            eprintln!(
                "Usage : pointage-noeud [--donnees DIR] <commande>\n\
                 \x20 verifier                              revérifie tout le journal\n\
                 \x20 sauvegarde --vers DIR                 copie cohérente du journal + clé du nœud\n\
                 \x20 serve [--adresse 127.0.0.1:8080] [--web ./web]\n\
                 \x20 serve --boite [--adresse 127.0.0.1:8080]  boîte aux lettres chiffrée seule"
            );
            std::process::exit(2);
        }
    }
}

/// POINTAGE_METRIQUES_ADRESSE : où servir /metrics (désactivé si vide). À garder
/// hors du tunnel public : réseau interne Docker ou 127.0.0.1 de l'hôte.
fn adresse_metriques() -> Option<String> {
    std::env::var("POINTAGE_METRIQUES_ADRESSE")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Entier positif lu dans une variable d'environnement, si elle est renseignée.
fn env_nombre(nom: &str) -> Option<u64> {
    std::env::var(nom)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
}

async fn servir_boite(donnees: &std::path::Path, adresse: Option<String>) {
    let adresse = adresse.unwrap_or_else(|| "127.0.0.1:8080".into());
    // POINTAGE_BOITE_MAX_MO : plafond de la base (1024 Mo par défaut).
    let plafond = env_nombre("POINTAGE_BOITE_MAX_MO")
        .map_or(pointage_core::boite::PLAFOND_DEFAUT, |mo| mo * 1024 * 1024);
    // POINTAGE_BOITE_QUOTA_MO : quota d'une boîte (le plafond par défaut) ;
    // POINTAGE_BOITE_MAX : nombre de boîtes hébergées (10 par défaut).
    let quota = env_nombre("POINTAGE_BOITE_QUOTA_MO").map_or(plafond, |mo| mo * 1024 * 1024);
    let boites_max = env_nombre("POINTAGE_BOITE_MAX")
        .map_or(pointage_core::boite::BOITES_MAX_DEFAUT, |n| n as i64);
    let b = Arc::new(
        pointage_core::boite::Boite::ouvrir(&donnees.join("boite.sqlite"))
            .expect("ouverture de la boîte")
            .avec_plafond(plafond)
            .avec_quota(quota)
            .avec_boites_max(boites_max),
    );
    // POINTAGE_BOITE_FICHIERS_JOURS : durée de vie des fichiers (30 jours par
    // défaut, 0 = jamais), ADR 0015.
    let jours = env_nombre("POINTAGE_BOITE_FICHIERS_JOURS").unwrap_or(boite::FICHIERS_JOURS_DEFAUT);
    if jours > 0 {
        tokio::spawn(boite::purger_regulierement(Arc::clone(&b), jours));
    }
    // Clé VAPID créée au premier démarrage ; POINTAGE_VAPID_SUB : contact du
    // serveur, transmis au distributeur de notifications.
    let cle = reveil::charger_cle(donnees).expect("clé VAPID");
    let sub = std::env::var("POINTAGE_VAPID_SUB")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "mailto:admin@exemple.fr".into());
    let reveil = std::sync::Arc::new(reveil::Reveil::nouveau(cle, sub));
    let app = boite::routes(Arc::clone(&b), reveil)
        .layer(middleware::from_fn(entetes_securite))
        .layer(middleware::from_fn(limite::limiter))
        .layer(middleware::from_fn(journaliser))
        .layer(middleware::from_fn(metriques::mesurer));
    if let Some(a) = adresse_metriques() {
        let b = Arc::clone(&b);
        let totaux = move || {
            b.statistiques()
                .map(|s| metriques::rendre_boite(&s))
                .unwrap_or_default()
        };
        tokio::spawn(metriques::servir(a, Arc::new(totaux)));
    }
    let l = tokio::net::TcpListener::bind(&adresse).await.expect("bind");
    log(format_args!(
        "boîte aux lettres en écoute sur http://{adresse}, plafond {} Mo, {} Mo et {boites_max} boîtes au plus",
        plafond / 1024 / 1024,
        quota / 1024 / 1024
    ));
    axum::serve(l, app).await.unwrap();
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
    let chemin = chemin_journalise(req.uri().path());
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

/// Chemin tel qu'il sera journalisé : le défi de connexion à la console est masqué.
fn chemin_journalise(chemin: &str) -> String {
    match chemin.strip_prefix("/api/console/defi/") {
        Some(reste) => {
            let suite = reste.split_once('/').map_or("", |(_, s)| s);
            format!("/api/console/defi/…/{suite}")
        }
        None => chemin.to_string(),
    }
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

/// Politique de contenu de la console : aucun script ni style en ligne, rien
/// d'autre que le nœud lui-même ; le QR est un SVG inséré dans la page.
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; \
img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; \
base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// En-têtes de sécurité sur toutes les réponses : pas d'interprétation du type,
/// pas d'affichage dans un cadre, pas d'adresse transmise aux liens sortants.
async fn entetes_securite(req: Request, next: Next) -> Response {
    let mut rep = next.run(req).await;
    let h = rep.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    rep
}

/// Auteur et numéro d'un événement, pour les logs, sans rien lire d'autre.
fn auteur_seq(charge: &str) -> (String, String) {
    let ev: Value = serde_json::from_str(charge).unwrap_or_default();
    let auteur = ev["auteur"].as_str().map(|a| court(a).to_string());
    (auteur.unwrap_or_else(|| "?".into()), ev["seq"].to_string())
}

/// Au démarrage, dit où en est le rattachement, sans jamais afficher le code.
fn annoncer_rattachement(j: &Journal) {
    let code = std::env::var("POINTAGE_INVITATION").unwrap_or_default();
    let code = code.trim();
    if !code.is_empty() {
        let _ = INVITATION_NOEUD.set(code.to_string());
    }
    match (j.entreprise().ok().flatten(), code.is_empty()) {
        (Some(_), _) => log(format_args!("nœud rattaché à son entreprise")),
        // Le code de rattachement est le seul secret écrit dans les logs : il ne
        // sert que 10 min, à celui qui a la main sur la machine (ADR 0010).
        (None, true) => log(format_args!(
            "nœud vierge : code de rattachement {}, valable 10 min. Ouvre la page du nœud, \
             saisis ce code puis scanne le QR depuis l'appli \
             (ou mets un code d'invitation « nœud » dans POINTAGE_INVITATION)",
            console_api::code_rattachement()
        )),
        (None, false) => log(format_args!(
            "nœud vierge : invitation configurée, en attente de la genèse de l'entreprise"
        )),
    }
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
struct DemandeQr {
    texte: String,
}

/// QR d'un lien d'invitation, pour l'afficher sur l'appareil du responsable.
/// Le nœud ne garde ni ne journalise le texte.
async fn qr(
    State(e): State<Etat>,
    h: HeaderMap,
    Json(d): Json<DemandeQr>,
) -> Result<Json<Value>, Erreur> {
    let auth = h
        .get("x-pointage-auth")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "authentification manquante"))?;
    e.lock()
        .await
        .authentifier_une_fois(auth, "POST /api/qr")
        .map_err(|x| err(StatusCode::UNAUTHORIZED, x))?;
    if d.texte.len() > 300 {
        return Err(err(StatusCode::BAD_REQUEST, "texte trop long"));
    }
    let svg = qrcode::QrCode::new(d.texte.as_bytes())
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "QR impossible"))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .build();
    Ok(Json(json!({ "qr_svg": svg })))
}

#[derive(Deserialize)]
pub(crate) struct Envoi {
    /// Texte JSON exact qui a été signé (pas de canonicalisation à gérer).
    pub(crate) charge: String,
    pub(crate) sig: String,
}

/// Publie un lot d'événements, dans l'ordre. Idempotent : un événement déjà
/// connu est acquitté sans être réécrit.
async fn publier(
    State(e): State<Etat>,
    Json(lot): Json<Vec<Envoi>>,
) -> Result<Json<Value>, Erreur> {
    let mut j = e.lock().await;
    let total = lot.len();
    if j.entreprise().ok().flatten().is_none() {
        return Ok(Json(adopter(&mut j, lot)));
    }
    let mut acquis = vec![];
    for ev in lot {
        match j.ajouter(&ev.charge, &ev.sig) {
            Ok(r) => acquis.push(r),
            Err(x) => {
                let (auteur, seq) = auteur_seq(&ev.charge);
                log(format_args!(
                    "lot refusé appareil={auteur} seq={seq} ({}/{total} acquis) : {x}",
                    acquis.len()
                ));
                if !acquis.is_empty() {
                    console_api::signaler_admission();
                }
                return Ok(Json(json!({ "acquis": acquis, "rejet": x })));
            }
        }
    }
    log(format_args!("lot reçu : {total} événement(s)"));
    if total > 0 {
        console_api::signaler_admission();
    }
    Ok(Json(json!({ "acquis": acquis })))
}

/// Envoi reçu par un nœud vierge : tentative de rattachement (ADR 0002).
fn adopter(j: &mut Journal, lot: Vec<Envoi>) -> Value {
    let Some(code) = INVITATION_NOEUD.get() else {
        let x = "nœud vierge : pas encore invité (POINTAGE_INVITATION)";
        log(format_args!("lot refusé : {x}"));
        return json!({ "acquis": [], "rejet": x });
    };
    let lot: Vec<(String, String)> = lot.into_iter().map(|e| (e.charge, e.sig)).collect();
    match j.adopter(&lot, code) {
        Ok(acquis) => {
            log(format_args!(
                "nœud rattaché : {} événement(s) reçus, adhésion du nœud signée",
                acquis.len()
            ));
            json!({ "acquis": acquis })
        }
        Err(x) => {
            log(format_args!("rattachement refusé : {x}"));
            json!({ "acquis": [], "rejet": x })
        }
    }
}

#[derive(Deserialize)]
struct Depuis {
    depuis: Option<i64>,
    /// 1 : messages des chantiers clôturés en maillons (ADR 0012).
    differer: Option<u8>,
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
    j.authentifier_une_fois(auth, "GET /api/evenements")
        .map_err(|x| {
            let appareil = court(auth.split('.').next().unwrap_or(""));
            log(format_args!("lecture refusée appareil={appareil} : {x}"));
            err(StatusCode::UNAUTHORIZED, x)
        })?;
    let depuis = q.depuis.unwrap_or(0);
    // Un appareil récent demande les messages des chantiers clôturés en maillons (ADR 0012).
    let evs = if q.differer == Some(1) {
        j.lire_depuis_differe(depuis)
    } else {
        j.lire_depuis(depuis)
    }
    .map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?;
    Ok(Json(json!({ "evenements": evs, "heure_noeud": now_ms() })))
}

/// Messages d'un chantier, en entier : l'appareil comble ses maillons à l'ouverture du fil.
async fn lire_canal(
    State(e): State<Etat>,
    Path(canal): Path<String>,
    h: HeaderMap,
) -> Result<Json<Value>, Erreur> {
    if !hash_valide(&canal) {
        return Err(err(StatusCode::BAD_REQUEST, "chantier invalide"));
    }
    let j = e.lock().await;
    let auth = h
        .get("x-pointage-auth")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "authentification manquante"))?;
    j.authentifier_une_fois(auth, &format!("GET /api/evenements/canal/{canal}"))
        .map_err(|x| err(StatusCode::UNAUTHORIZED, x))?;
    let evs = j
        .messages_du_canal(&canal)
        .map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?;
    Ok(Json(json!({ "evenements": evs })))
}

/// Vérifie l'en-tête d'un membre pour « METHODE /api/fichiers/{hash} » et
/// renvoie le chemin du fichier. Le hash est validé avant tout accès disque.
async fn acces_fichier(
    e: &Etat,
    h: &HeaderMap,
    methode: &str,
    hash: &str,
) -> Result<PathBuf, Erreur> {
    if !hash_valide(hash) {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "identifiant de fichier invalide",
        ));
    }
    let auth = h
        .get("x-pointage-auth")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "authentification manquante"))?;
    e.lock()
        .await
        .authentifier_une_fois(auth, &format!("{methode} /api/fichiers/{hash}"))
        .map_err(|x| err(StatusCode::UNAUTHORIZED, x))?;
    let dossier = DOSSIER_FICHIERS
        .get()
        .ok_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "stockage indisponible"))?;
    Ok(dossier.join(hash))
}

/// Dépôt d'un fichier (corps brut). Le nœud recalcule le SHA-256 : le nom est
/// une preuve du contenu. Écriture atomique (temporaire puis rename), idempotente.
async fn deposer_fichier(
    State(e): State<Etat>,
    Path(hash): Path<String>,
    h: HeaderMap,
    corps: Bytes,
) -> Result<StatusCode, Erreur> {
    let chemin = acces_fichier(&e, &h, "PUT", &hash).await?;
    if corps.is_empty() || corps.len() as i64 > PHOTO_TAILLE_MAX {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "taille de 1 octet à 5 Mo requise",
        ));
    }
    if journal::sha256_hex(&corps) != hash {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "le contenu ne correspond pas au hash",
        ));
    }
    if chemin.exists() {
        return Ok(StatusCode::NO_CONTENT);
    }
    let temporaire = chemin.with_extension("tmp");
    let ecrit =
        std::fs::write(&temporaire, &corps).and_then(|_| std::fs::rename(&temporaire, &chemin));
    ecrit.map_err(|_| {
        let _ = std::fs::remove_file(&temporaire);
        err(StatusCode::INTERNAL_SERVER_ERROR, "écriture impossible")
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Au plus autant de hashes par réponse : l'appareil repasse à la synchro suivante.
const MANQUANTS_MAX: usize = 500;

/// Fichiers cités par le journal et absents du disque du nœud (ADR 0011) : tout
/// membre qui en possède un le dépose par PUT, quel qu'en soit l'auteur.
async fn fichiers_manquants(State(e): State<Etat>, h: HeaderMap) -> Result<Json<Value>, Erreur> {
    let auth = h
        .get("x-pointage-auth")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "authentification manquante"))?;
    let j = e.lock().await;
    j.authentifier_une_fois(auth, "GET /api/fichiers/manquants")
        .map_err(|x| err(StatusCode::UNAUTHORIZED, x))?;
    let cites = j
        .fichiers_cites()
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "journal illisible"))?;
    drop(j);
    let dossier = DOSSIER_FICHIERS
        .get()
        .ok_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "stockage indisponible"))?;
    let manquants: Vec<String> = cites
        .into_iter()
        .filter(|f| !dossier.join(f).exists())
        .take(MANQUANTS_MAX)
        .collect();
    Ok(Json(json!({ "manquants": manquants })))
}

/// Lecture d'un fichier déposé, réservée aux membres.
async fn lire_fichier(
    State(e): State<Etat>,
    Path(hash): Path<String>,
    h: HeaderMap,
) -> Result<Response, Erreur> {
    let chemin = acces_fichier(&e, &h, "GET", &hash).await?;
    let octets =
        std::fs::read(&chemin).map_err(|_| err(StatusCode::NOT_FOUND, "fichier inconnu"))?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], octets).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_de_fichier_valide_seulement_en_hex_minuscule() {
        assert!(hash_valide(&"0f".repeat(32)));
        assert!(!hash_valide(&"0F".repeat(32)));
        assert!(!hash_valide("../../etc/passwd"));
        assert!(!hash_valide(&"a".repeat(63)));
        assert!(!hash_valide(&format!("{}/", "a".repeat(63))));
    }

    #[test]
    fn le_hash_du_contenu_nomme_le_fichier() {
        let h = journal::sha256_hex(b"photo");
        assert!(hash_valide(&h));
        assert_ne!(h, journal::sha256_hex(b"autre"));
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
    fn le_defi_de_console_n_est_pas_journalise() {
        let d = "ab".repeat(32);
        let c = chemin_journalise(&format!("/api/console/defi/{d}/accepter"));
        assert_eq!(c, "/api/console/defi/…/accepter");
        assert_eq!(chemin_journalise("/api/info"), "/api/info");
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
