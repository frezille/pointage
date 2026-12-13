//! Limite de débit, sans dépendance : une fenêtre fixe d'une minute par source.
//!
//! Derrière un tunnel ou un proxy, toutes les requêtes arrivent de la même
//! adresse. La source est donc, au choix de l'installateur :
//! - l'adresse du client lue dans un en-tête posé par son proxy
//!   (POINTAGE_ENTETE_IP, par exemple cf-connecting-ip ou x-real-ip) ;
//! - sinon, l'identité annoncée par la requête : clé d'appareil, boîte, ou
//!   « anonyme ». Elle n'est pas prouvée à ce stade : la limite freine un client
//!   défaillant ou un abus naïf, pas un attaquant qui change de clé à chaque
//!   requête. Seul l'en-tête du proxy couvre ce cas.

use axum::{
    Json,
    extract::Request,
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// Requêtes admises par source et par minute. Une synchro fait quelques
/// requêtes toutes les 10 à 30 s ; un premier téléchargement de photos en fait
/// une par photo, et reprend au cycle suivant s'il est freiné.
const PAR_MINUTE: u32 = 300;
/// Sources « anonyme » (console, fichiers de l'appli, info) : une seule source
/// pour tous quand le proxy ne donne pas l'adresse du client.
const PAR_MINUTE_ANONYME: u32 = 1200;
const FENETRE_MS: i64 = 60_000;
/// Au-delà, les fenêtres expirées sont purgées pour borner la mémoire.
const SOURCES_MAX: usize = 10_000;

#[derive(Default)]
pub struct Limiteur {
    fenetres: HashMap<String, (i64, u32)>,
}

impl Limiteur {
    /// Compte une requête de `source` à l'instant `maintenant` ; faux si la
    /// limite de la minute en cours est dépassée.
    pub fn admettre(&mut self, source: &str, plafond: u32, maintenant: i64) -> bool {
        if self.fenetres.len() >= SOURCES_MAX {
            self.fenetres
                .retain(|_, (debut, _)| maintenant - *debut < FENETRE_MS);
        }
        let f = self
            .fenetres
            .entry(source.to_string())
            .or_insert((maintenant, 0));
        if maintenant - f.0 >= FENETRE_MS {
            *f = (maintenant, 0);
        }
        f.1 += 1;
        f.1 <= plafond
    }
}

static LIMITEUR: LazyLock<Mutex<Limiteur>> = LazyLock::new(Mutex::default);

/// Nom de l'en-tête qui porte l'adresse du client, fixé par l'installateur.
static ENTETE_IP: LazyLock<Option<String>> = LazyLock::new(|| {
    std::env::var("POINTAGE_ENTETE_IP")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
});

/// En-tête d'adresse du client choisi par l'installateur, s'il y en a un.
pub fn nom_entete_ip() -> Option<&'static str> {
    ENTETE_IP.as_deref()
}

/// Source d'une requête et plafond qui s'y applique.
pub fn source(req: &Request, entete_ip: Option<&str>) -> (String, u32) {
    let h = req.headers();
    let lire = |nom: &str| h.get(nom).and_then(|v| v.to_str().ok());
    if let Some(ip) = entete_ip.and_then(lire) {
        return (format!("ip:{}", ip.trim()), PAR_MINUTE);
    }
    if let Some(cle) = lire("x-pointage-auth").and_then(|a| a.split('.').next()) {
        return (format!("cle:{cle}"), PAR_MINUTE);
    }
    let chemin = req.uri().path();
    if let Some(id) = chemin
        .strip_prefix("/boite/")
        .map(|r| r.split('/').next().unwrap_or(""))
        && !id.is_empty()
        && id != "vapid"
    {
        return (format!("boite:{id}"), PAR_MINUTE);
    }
    ("anonyme".into(), PAR_MINUTE_ANONYME)
}

pub async fn limiter(req: Request, next: Next) -> Response {
    let (src, plafond) = source(&req, ENTETE_IP.as_deref());
    let ok = LIMITEUR.lock().unwrap_or_else(|e| e.into_inner()).admettre(
        &src,
        plafond,
        pointage_core::journal::now_ms(),
    );
    if !ok {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "erreur": "trop de requêtes, réessaie dans une minute" })),
        )
            .into_response();
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    fn requete(chemin: &str, entetes: &[(&str, &str)]) -> Request {
        let mut r = Request::builder().uri(chemin);
        for (n, v) in entetes {
            r = r.header(*n, *v);
        }
        r.body(Body::empty()).unwrap()
    }

    #[test]
    fn fenetre_d_une_minute_par_source() {
        let mut l = Limiteur::default();
        for _ in 0..3 {
            assert!(l.admettre("a", 3, 1_000));
        }
        assert!(!l.admettre("a", 3, 1_500), "quatrième requête de la minute");
        assert!(
            l.admettre("b", 3, 1_500),
            "une autre source n'est pas freinée"
        );
        assert!(l.admettre("a", 3, 61_000), "nouvelle minute");
    }

    #[test]
    fn source_ip_du_proxy_puis_cle_puis_boite() {
        let r = requete(
            "/api/evenements",
            &[("x-pointage-auth", "abc.1.sig"), ("x-real-ip", "1.2.3.4")],
        );
        assert_eq!(source(&r, Some("x-real-ip")).0, "ip:1.2.3.4");
        assert_eq!(source(&r, None).0, "cle:abc");
        let r = requete("/boite/0011/fichiers/x", &[]);
        assert_eq!(source(&r, None).0, "boite:0011");
        let r = requete("/boite/vapid", &[]);
        assert_eq!(source(&r, None), ("anonyme".into(), PAR_MINUTE_ANONYME));
    }
}
