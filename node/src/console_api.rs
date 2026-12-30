//! Routes de la console web du nœud (ADR 0009). Lecture seule : aucune route
//! n'écrit dans le journal. Toutes, sauf la connexion, exigent une session
//! ouverte par un responsable, et revérifient son rôle à chaque appel.

use axum::extract::Query;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use pointage_core::{
    heures,
    journal::{hash_valide, now_ms},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{LazyLock, Mutex};

use crate::console::{self, Sessions};
use crate::rejeu::AuthentifierUneFois;
use crate::{DEMARRAGE, DOSSIER_FICHIERS, Erreur, Etat, VERSION_APPLI, court, err, log};

static SESSIONS: LazyLock<Mutex<Sessions>> = LazyLock::new(Mutex::default);

fn sessions() -> std::sync::MutexGuard<'static, Sessions> {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn routes() -> Router<Etat> {
    Router::new()
        .route("/api/console/defi", post(defi))
        .route("/api/console/defi/{defi}", get(provenance))
        .route("/api/console/defi/{defi}/accepter", post(accepter))
        .route("/api/console/session", post(session))
        .route("/api/console/donnees", get(donnees))
        .route("/api/console/etat", get(etat))
        .route("/api/console/attendre", get(attendre))
        .route("/api/console/fichiers/{hash}", get(fichier))
        .route("/api/console/deconnexion", post(deconnexion))
        .route("/api/console/sessions/{id}/fermer", post(fermer))
        .route("/api/console/rattachement", get(rattachement))
        .route("/api/rattacher", post(rattacher))
}

const RESERVE: &str = "réservé aux responsables";

/// Compteur des admissions depuis le démarrage : la console attend qu'il change
/// pour recharger, au lieu d'interroger le nœud à intervalle fixe.
static ADMISSIONS: std::sync::LazyLock<tokio::sync::watch::Sender<u64>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::Sender::new(0));

/// Durée maximale d'une attente : sous le délai des proxys courants (100 s chez
/// certains tunnels), et assez longue pour peu de requêtes.
const ATTENTE: std::time::Duration = std::time::Duration::from_secs(25);

/// À appeler après chaque admission d'événements : réveille les consoles qui attendent.
pub(crate) fn signaler_admission() {
    ADMISSIONS.send_modify(|n| *n += 1);
}

#[derive(Deserialize)]
struct Depuis {
    depuis: Option<u64>,
}

/// Rend le compteur dès qu'il diffère de `depuis` (un redémarrage le remet à
/// zéro : « différent », pas « plus grand »), sinon au bout de 25 s.
async fn attendre(
    State(e): State<Etat>,
    h: HeaderMap,
    Query(q): Query<Depuis>,
) -> Result<Json<Value>, Erreur> {
    session_de(&*e.lock().await, &h)?;
    let mut rx = ADMISSIONS.subscribe();
    let actuel = *rx.borrow_and_update();
    if q.depuis.is_some_and(|d| d == actuel) {
        let _ = tokio::time::timeout(ATTENTE, rx.changed()).await;
    }
    Ok(Json(json!({ "version": *rx.borrow() })))
}

/// Nouveau défi de connexion, avec son QR. Public : sans téléphone de
/// responsable pour le signer, un défi ne donne accès à rien.
async fn defi(State(e): State<Etat>, h: HeaderMap) -> Result<Json<Value>, Erreur> {
    let j = e.lock().await;
    let entreprise = j
        .entreprise()
        .map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?
        .ok_or_else(|| {
            err(
                StatusCode::CONFLICT,
                "nœud pas encore rattaché : invite-le depuis l'appli",
            )
        })?;
    let lire = |nom: &str| h.get(nom).and_then(|v| v.to_str().ok());
    let provenance = console::Provenance {
        appareil: console::appareil_du_navigateur(lire("user-agent").unwrap_or("")),
        ip: crate::limite::nom_entete_ip()
            .and_then(lire)
            .map(|ip| ip.split(',').next().unwrap_or("").trim().to_string())
            .filter(|ip| !ip.is_empty() && ip.len() <= 45),
        cree: 0,
    };
    let (d, secret) = sessions()
        .nouveau_defi_de(now_ms(), provenance)
        .map_err(|x| err(StatusCode::TOO_MANY_REQUESTS, x))?;
    let svg = qrcode::QrCode::new(console::texte_qr(&j.cle_publique(), &d).as_bytes())
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "QR impossible"))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .build();
    Ok(Json(json!({
        "defi": d, "secret": secret, "qr_svg": svg,
        "valable_ms": console::DUREE_DEFI_MS, "entreprise": entreprise,
    })))
}

/// Le téléphone d'un responsable lit qui a demandé le défi scanné, avant de le
/// signer (en-tête x-pointage-auth sur « GET /api/console/defi/{defi} »).
async fn provenance(
    State(e): State<Etat>,
    Path(d): Path<String>,
    h: HeaderMap,
) -> Result<Json<Value>, Erreur> {
    let j = e.lock().await;
    let auth = h
        .get("x-pointage-auth")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "authentification manquante"))?;
    let cle = j
        .authentifier_une_fois(auth, &format!("GET /api/console/defi/{d}"))
        .map_err(|x| err(StatusCode::UNAUTHORIZED, x))?;
    if j.role(&cle).ok().flatten().as_deref() != Some("responsable") {
        return Err(err(StatusCode::FORBIDDEN, RESERVE));
    }
    let maintenant = now_ms();
    let p = sessions().provenance(&d, maintenant).ok_or_else(|| {
        err(
            StatusCode::GONE,
            "code expiré : rafraîchis la page de l'ordinateur",
        )
    })?;
    Ok(Json(json!({
        "appareil": p.appareil, "ip": p.ip, "age_ms": maintenant - p.cree,
    })))
}

/// Le téléphone d'un responsable signe le défi scanné (en-tête x-pointage-auth
/// sur « POST /api/console/defi/{defi}/accepter »).
async fn accepter(
    State(e): State<Etat>,
    Path(d): Path<String>,
    h: HeaderMap,
) -> Result<Json<Value>, Erreur> {
    let j = e.lock().await;
    let auth = h
        .get("x-pointage-auth")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "authentification manquante"))?;
    let cle = j
        .authentifier_une_fois(auth, &format!("POST /api/console/defi/{d}/accepter"))
        .map_err(|x| err(StatusCode::UNAUTHORIZED, x))?;
    let role = j
        .role(&cle)
        .map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?;
    if role.as_deref() != Some("responsable") {
        log(format_args!(
            "console refusée appareil={} : rôle",
            court(&cle)
        ));
        return Err(err(StatusCode::FORBIDDEN, RESERVE));
    }
    sessions()
        .accepter(&d, &cle, now_ms())
        .map_err(|x| err(StatusCode::GONE, x))?;
    log(format_args!(
        "console : défi signé par appareil={}",
        court(&cle)
    ));
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Retrait {
    defi: String,
    secret: String,
}

/// Le navigateur réclame sa session : 202 tant que le QR n'est pas scanné.
async fn session(Json(r): Json<Retrait>) -> Result<Response, Erreur> {
    let pris = sessions()
        .retirer(&r.defi, &r.secret, now_ms())
        .map_err(|x| err(StatusCode::GONE, x))?;
    let Some((jeton, cle)) = pris else {
        return Ok((StatusCode::ACCEPTED, Json(json!({ "attente": true }))).into_response());
    };
    log(format_args!(
        "console : session ouverte appareil={}",
        court(&cle)
    ));
    avec_cookie(console::cookie(&jeton), json!({ "ok": true }))
}

fn avec_cookie(c: String, corps: Value) -> Result<Response, Erreur> {
    let v =
        HeaderValue::from_str(&c).map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "cookie"))?;
    Ok(([(header::SET_COOKIE, v)], Json(corps)).into_response())
}

/// Session du cookie : (hash du jeton, clé de l'appareil). Un membre qui n'est
/// plus responsable perd aussitôt sa session.
fn session_de(
    j: &pointage_core::journal::Journal,
    h: &HeaderMap,
) -> Result<(String, String), Erreur> {
    let jeton = h
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(console::jeton_du_cookie)
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "non connecté"))?;
    let (hash, cle) = sessions()
        .session(jeton, now_ms())
        .map(|(h, s)| (h, s.cle.clone()))
        .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "session expirée"))?;
    let role = j
        .role(&cle)
        .map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?;
    if role.as_deref() != Some("responsable") {
        sessions().fermer(&hash);
        return Err(err(StatusCode::FORBIDDEN, RESERVE));
    }
    Ok((hash, cle))
}

/// Tout ce qu'affiche la console : membres, événements et journées de pointage
/// effectives (corrections appliquées par le cœur, comme sur le téléphone).
async fn donnees(State(e): State<Etat>, h: HeaderMap) -> Result<Json<Value>, Erreur> {
    let j = e.lock().await;
    let (_, moi) = session_de(&j, &h)?;
    let ie = |x| err(StatusCode::INTERNAL_SERVER_ERROR, x);
    let evs = j.evenements().map_err(ie)?;
    let membres: Vec<Value> = j
        .membres()
        .map_err(ie)?
        .into_iter()
        .map(|(cle, nom, role, depuis)| {
            let dernier = evs
                .iter()
                .filter(|e| e["auteur"] == cle.as_str())
                .filter_map(|e| e["recu_le"].as_i64())
                .max();
            let retrait = j.retrait(&cle).ok().flatten().map(
                |(le, par, avant)| json!({ "le": le, "par": par, "role_avant": avant }),
            );
            json!({ "cle": cle, "nom": nom, "role": role, "depuis": depuis, "dernier": dernier, "retrait": retrait })
        })
        .collect();
    let journees: Vec<Value> = heures::journees_effectives(&evs, None)
        .into_iter()
        .map(|x| {
            json!({
                "hash": x.hash, "auteur": x.auteur, "canal": x.canal, "jour": x.jour,
                "depart": x.depart, "lieu_depart": x.lieu_depart,
                "retour": x.retour, "lieu_retour": x.lieu_retour,
                "trajet_aller_min": x.trajet_aller_min, "trajet_retour_min": x.trajet_retour_min,
                "pause_min": x.pause_min, "corrige": x.corrige, "motifs": x.motifs,
                "brouillon": x.brouillon, "note": x.note,
                "amplitude_min": x.amplitude_min(), "total_min": x.total_min(), "sur_site_min": x.sur_site_min(),
            })
        })
        .collect();
    Ok(Json(json!({
        "entreprise": j.entreprise().map_err(ie)?,
        "moi": moi, "noeud": j.cle_publique(),
        "membres": membres, "evenements": evs, "journees": journees,
        "heure_noeud": now_ms(),
    })))
}

/// Santé du nœud : intégrité du journal, place prise, sessions ouvertes.
/// Dernière vérification complète : (derniers rangs, quand, résultat).
static INTEGRITE: LazyLock<Mutex<Option<Verification>>> = LazyLock::new(Mutex::default);
type Verification = ((i64, i64), i64, Value);
/// Même sans ajout, le journal est revérifié en entier au plus toutes les minutes :
/// la console se rafraîchit à chaque événement, et chaque appel relisait tout.
const INTEGRITE_VALIDE_MS: i64 = 60_000;

fn integrite(j: &pointage_core::journal::Journal) -> Value {
    let rangs = j.derniers_rangs().ok();
    let mut cache = INTEGRITE.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(r), Some((rc, quand, v))) = (rangs, cache.as_ref())
        && r == *rc
        && now_ms() - quand < INTEGRITE_VALIDE_MS
    {
        return v.clone();
    }
    let v = match j.verifier_tout() {
        Ok(n) => json!({ "ok": true, "evenements": n }),
        Err(x) => json!({ "ok": false, "erreur": x }),
    };
    if let Some(r) = rangs {
        *cache = Some((r, now_ms(), v.clone()));
    }
    v
}

async fn etat(State(e): State<Etat>, h: HeaderMap) -> Result<Json<Value>, Erreur> {
    let j = e.lock().await;
    let (courante, _) = session_de(&j, &h)?;
    let integrite = integrite(&j);
    let dossier = DOSSIER_FICHIERS.get();
    let (nombre, octets) = dossier
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|it| {
            it.flatten()
                .filter_map(|f| f.metadata().ok())
                .filter(|m| m.is_file())
                .fold((0u64, 0u64), |(n, o), m| (n + 1, o + m.len()))
        })
        .unwrap_or_default();
    // Base et journal WAL : la base seule sous-estime la place prise.
    let journal_octets: u64 = dossier
        .and_then(|d| d.parent())
        .map(|d| {
            ["journal.sqlite", "journal.sqlite-wal"]
                .iter()
                .filter_map(|f| std::fs::metadata(d.join(f)).ok())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0);
    let noms: std::collections::HashMap<String, String> = j
        .membres()
        .map_err(|x| err(StatusCode::INTERNAL_SERVER_ERROR, x))?
        .into_iter()
        .map(|(cle, nom, _, _)| (cle, nom))
        .collect();
    let liste: Vec<Value> = sessions()
        .liste(now_ms())
        .into_iter()
        .map(|(hash, s)| {
            json!({
                "id": console::id_court(hash), "nom": noms.get(&s.cle),
                "cree": s.cree, "expire": s.expire, "courante": *hash == courante,
            })
        })
        .collect();
    Ok(Json(json!({
        "integrite": integrite, "journal_octets": journal_octets,
        "fichiers": { "nombre": nombre, "octets": octets },
        "version": env!("CARGO_PKG_VERSION"), "version_appli": VERSION_APPLI.get(),
        "sessions": liste,
    })))
}

/// Photo d'un fil, pour la console.
async fn fichier(
    State(e): State<Etat>,
    Path(hash): Path<String>,
    h: HeaderMap,
) -> Result<Response, Erreur> {
    session_de(&*e.lock().await, &h)?;
    if !hash_valide(&hash) {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "identifiant de fichier invalide",
        ));
    }
    let chemin = DOSSIER_FICHIERS
        .get()
        .ok_or_else(|| err(StatusCode::INTERNAL_SERVER_ERROR, "stockage indisponible"))?
        .join(&hash);
    let octets =
        std::fs::read(chemin).map_err(|_| err(StatusCode::NOT_FOUND, "fichier inconnu"))?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        octets,
    )
        .into_response())
}

async fn deconnexion(h: HeaderMap) -> Result<Response, Erreur> {
    if let Some(jeton) = h
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(console::jeton_du_cookie)
    {
        let mut s = sessions();
        if let Some((hash, _)) = s.session(jeton, now_ms()) {
            s.fermer(&hash);
        }
    }
    avec_cookie(console::cookie_efface(), json!({ "ok": true }))
}

/// Ferme une autre session (navigateur oublié ailleurs).
async fn fermer(
    State(e): State<Etat>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<Json<Value>, Erreur> {
    session_de(&*e.lock().await, &h)?;
    if !sessions().fermer_id(&id) {
        return Err(err(StatusCode::NOT_FOUND, "session inconnue"));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Code de rattachement du nœud vierge, tiré au démarrage (ADR 0010).
static CODE_RATTACHEMENT: LazyLock<Mutex<console::CodeRattachement>> =
    LazyLock::new(|| Mutex::new(console::CodeRattachement::nouveau()));

/// Code à écrire dans les logs au démarrage d'un nœud vierge.
pub fn code_rattachement() -> String {
    code().code().to_string()
}

fn code() -> std::sync::MutexGuard<'static, console::CodeRattachement> {
    CODE_RATTACHEMENT.lock().unwrap_or_else(|e| e.into_inner())
}

fn fenetre() -> bool {
    console::fenetre_ouverte(*DEMARRAGE.get().unwrap_or(&0), now_ms()) && !code().epuise()
}

/// Vérifie le code saisi ou scanné ; un code faux compte, et ferme la fenêtre au cinquième.
fn verifier_code(propose: &str) -> Result<(), Erreur> {
    code().verifier(propose).map_err(|x| {
        log(format_args!("rattachement : {x}"));
        err(StatusCode::FORBIDDEN, x)
    })
}

#[derive(Deserialize)]
struct Origine {
    origine: String,
    #[serde(default)]
    code: Option<String>,
}

/// Nœud vierge (ADR 0010) : QR « Rattacher ce nœud » tant que la fenêtre est ouverte.
async fn rattachement(
    State(e): State<Etat>,
    Query(o): Query<Origine>,
) -> Result<Json<Value>, Erreur> {
    let j = e.lock().await;
    if j.entreprise().ok().flatten().is_some() {
        return Err(err(StatusCode::CONFLICT, "nœud déjà rattaché"));
    }
    if !fenetre() {
        return Ok(Json(json!({ "ouvert": false })));
    }
    if !console::origine_valide(&o.origine) {
        return Err(err(StatusCode::BAD_REQUEST, "adresse du nœud invalide"));
    }
    let reste = console::FENETRE_RATTACHEMENT_MS - (now_ms() - DEMARRAGE.get().unwrap_or(&0));
    let Some(propose) = o.code.filter(|c| !c.trim().is_empty()) else {
        return Ok(Json(
            json!({ "ouvert": true, "code_requis": true, "reste_ms": reste }),
        ));
    };
    verifier_code(&propose)?;
    let texte = console::texte_qr_rattachement(&propose.trim().to_ascii_uppercase(), &o.origine);
    let svg = qrcode::QrCode::new(texte.as_bytes())
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "QR impossible"))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .build();
    Ok(Json(
        json!({ "ouvert": true, "qr_svg": svg, "reste_ms": reste }),
    ))
}

#[derive(Deserialize)]
struct Rattachement {
    code: String,
    /// Code de rattachement lu dans les logs, porté par le QR (ADR 0010).
    #[serde(default)]
    code_noeud: String,
    lot: Vec<crate::Envoi>,
}

/// Le téléphone d'un responsable remet au nœud vierge le journal de l'entreprise et
/// le code d'une invitation « noeud » : même adoption que POINTAGE_INVITATION.
async fn rattacher(
    State(e): State<Etat>,
    Json(r): Json<Rattachement>,
) -> Result<Json<Value>, Erreur> {
    let mut j = e.lock().await;
    if j.entreprise().ok().flatten().is_some() {
        return Err(err(StatusCode::CONFLICT, "nœud déjà rattaché"));
    }
    if !fenetre() {
        log(format_args!("rattachement par QR refusé : fenêtre fermée"));
        return Err(err(
            StatusCode::FORBIDDEN,
            "rattachement fermé : redémarre le nœud, puis scanne dans les 10 min",
        ));
    }
    verifier_code(&r.code_noeud)?;
    let lot: Vec<(String, String)> = r.lot.into_iter().map(|e| (e.charge, e.sig)).collect();
    match j.adopter(&lot, &r.code) {
        Ok(acquis) => {
            signaler_admission();
            log(format_args!(
                "nœud rattaché par QR : {} événement(s) reçus, adhésion du nœud signée",
                acquis.len()
            ));
            Ok(Json(json!({ "acquis": acquis })))
        }
        Err(x) => {
            log(format_args!("rattachement par QR refusé : {x}"));
            Err(err(StatusCode::BAD_REQUEST, x))
        }
    }
}
