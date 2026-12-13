//! Métriques au format texte Prometheus (ADR 0015), servies sur une adresse à
//! part (POINTAGE_METRIQUES_ADRESSE), jamais derrière le tunnel public.
//!
//! Seulement des agrégats sur tout le serveur : la route est le modèle déclaré
//! (`/boite/{id}`), jamais le chemin réel ; rien par boîte, par adresse IP ni
//! par endpoint de notification. Une courbe par boîte dirait à l'opérateur
//! quand une entreprise travaille, ce que l'ADR 0006 évite.

use axum::{
    Router,
    extract::{MatchedPath, Request},
    middleware::Next,
    response::Response,
    routing::get,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

/// Seuils de l'histogramme des durées, en secondes.
const SEUILS: [f64; 5] = [0.005, 0.025, 0.1, 0.5, 2.5];

#[derive(Default, Clone)]
struct Histogramme {
    /// Compte par seuil (cumulé au rendu), puis le total.
    paniers: [u64; SEUILS.len()],
    nombre: u64,
    somme: f64,
}

pub struct Metriques {
    debut: Instant,
    /// (méthode et modèle de route, classe de statut) → nombre de requêtes.
    requetes: Mutex<BTreeMap<(String, &'static str), u64>>,
    durees: Mutex<BTreeMap<String, Histogramme>>,
    pub attentes_en_cours: AtomicI64,
    pub reveils_ok: AtomicU64,
    pub reveils_retires: AtomicU64,
    pub reveils_echecs: AtomicU64,
    pub fichiers_purges: AtomicU64,
    /// Horodatage (ms) de la dernière purge réussie, 0 si aucune.
    pub derniere_purge_ms: AtomicI64,
}

pub static METRIQUES: LazyLock<Metriques> = LazyLock::new(|| Metriques {
    debut: Instant::now(),
    requetes: Mutex::default(),
    durees: Mutex::default(),
    attentes_en_cours: AtomicI64::new(0),
    reveils_ok: AtomicU64::new(0),
    reveils_retires: AtomicU64::new(0),
    reveils_echecs: AtomicU64::new(0),
    fichiers_purges: AtomicU64::new(0),
    derniere_purge_ms: AtomicI64::new(0),
});

/// Classe de statut : assez fine pour voir quotas et limites, sans plus.
fn classe(statut: u16) -> &'static str {
    match statut {
        429 => "429",
        507 => "507",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        _ => "5xx",
    }
}

impl Metriques {
    fn compter(&self, route: String, statut: u16, secondes: Option<f64>) {
        let mut r = self.requetes.lock().unwrap_or_else(|e| e.into_inner());
        *r.entry((route.clone(), classe(statut))).or_default() += 1;
        drop(r);
        // Les attentes longues durent 50 s par construction : hors histogramme.
        let Some(s) = secondes else { return };
        let mut d = self.durees.lock().unwrap_or_else(|e| e.into_inner());
        let h = d.entry(route).or_default();
        if let Some(i) = SEUILS.iter().position(|&seuil| s <= seuil) {
            h.paniers[i] += 1;
        }
        h.nombre += 1;
        h.somme += s;
    }

    /// Texte Prometheus des compteurs du processus, suivi de `supplement`.
    pub fn rendre(&self, supplement: &str) -> String {
        let mut t = String::new();
        let _ = writeln!(t, "# TYPE pointage_requetes_total counter");
        for ((route, classe), n) in self
            .requetes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            let _ = writeln!(
                t,
                "pointage_requetes_total{{route=\"{route}\",statut=\"{classe}\"}} {n}"
            );
        }
        let _ = writeln!(t, "# TYPE pointage_duree_secondes histogram");
        for (route, h) in self.durees.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            let mut cumul = 0;
            for (seuil, n) in SEUILS.iter().zip(h.paniers) {
                cumul += n;
                let _ = writeln!(
                    t,
                    "pointage_duree_secondes_bucket{{route=\"{route}\",le=\"{seuil}\"}} {cumul}"
                );
            }
            let _ = writeln!(
                t,
                "pointage_duree_secondes_bucket{{route=\"{route}\",le=\"+Inf\"}} {}",
                h.nombre
            );
            let _ = writeln!(
                t,
                "pointage_duree_secondes_sum{{route=\"{route}\"}} {}",
                h.somme
            );
            let _ = writeln!(
                t,
                "pointage_duree_secondes_count{{route=\"{route}\"}} {}",
                h.nombre
            );
        }
        let jauge = |t: &mut String, nom: &str, genre: &str, v: String| {
            let _ = writeln!(t, "# TYPE {nom} {genre}\n{nom} {v}");
        };
        let charge = |a: &AtomicU64| a.load(Ordering::Relaxed).to_string();
        jauge(
            &mut t,
            "pointage_demarre_depuis_secondes",
            "gauge",
            self.debut.elapsed().as_secs().to_string(),
        );
        if let Some(o) = memoire_residente() {
            jauge(
                &mut t,
                "pointage_memoire_residente_octets",
                "gauge",
                o.to_string(),
            );
        }
        jauge(
            &mut t,
            "pointage_attentes_en_cours",
            "gauge",
            self.attentes_en_cours.load(Ordering::Relaxed).to_string(),
        );
        let _ = writeln!(t, "# TYPE pointage_reveils_total counter");
        for (resultat, a) in [
            ("ok", &self.reveils_ok),
            ("retire", &self.reveils_retires),
            ("echec", &self.reveils_echecs),
        ] {
            let _ = writeln!(
                t,
                "pointage_reveils_total{{resultat=\"{resultat}\"}} {}",
                charge(a)
            );
        }
        jauge(
            &mut t,
            "pointage_boite_fichiers_purges_total",
            "counter",
            charge(&self.fichiers_purges),
        );
        jauge(
            &mut t,
            "pointage_boite_derniere_purge_horodatage_secondes",
            "gauge",
            (self.derniere_purge_ms.load(Ordering::Relaxed) / 1000).to_string(),
        );
        t.push_str(supplement);
        t
    }
}

/// Mémoire résidente du processus (Linux), sinon rien.
fn memoire_residente() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

/// Middleware : compte chaque requête par modèle de route et classe de statut.
/// Une requête sans route déclarée (fichiers statiques, 404) compte en « autre ».
pub async fn mesurer(req: Request, next: Next) -> Response {
    let modele = req
        .extensions()
        .get::<MatchedPath>()
        .map_or("autre", |m| m.as_str())
        .to_string();
    let route = format!("{} {modele}", req.method());
    let debut = Instant::now();
    let rep = next.run(req).await;
    let duree = (!modele.ends_with("/attendre")).then(|| debut.elapsed().as_secs_f64());
    METRIQUES.compter(route, rep.status().as_u16(), duree);
    rep
}

/// Sert `GET /metrics` sur `adresse`, avec en plus ce que rend `supplement`
/// (les totaux de la boîte, calculés à la demande).
pub async fn servir(adresse: String, supplement: Arc<dyn Fn() -> String + Send + Sync>) {
    let app = Router::new().route(
        "/metrics",
        get(move || {
            let supplement = Arc::clone(&supplement);
            async move {
                let s = tokio::task::spawn_blocking(move || supplement())
                    .await
                    .unwrap_or_default();
                (
                    [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
                    METRIQUES.rendre(&s),
                )
            }
        }),
    );
    match tokio::net::TcpListener::bind(&adresse).await {
        Ok(l) => {
            crate::log(format_args!("métriques sur http://{adresse}/metrics"));
            let _ = axum::serve(l, app).await;
        }
        Err(_) => crate::log(format_args!("métriques : adresse {adresse} indisponible")),
    }
}

/// Totaux de la boîte au format Prometheus. Aucun identifiant de boîte.
pub fn rendre_boite(s: &pointage_core::boite::Statistiques) -> String {
    let mut t = String::new();
    for (nom, v) in [
        ("pointage_boite_enveloppes_octets", s.octets_enveloppes),
        ("pointage_boite_fichiers_octets", s.octets_fichiers),
        ("pointage_boite_fichiers", s.fichiers),
        ("pointage_boite_fichiers_expires", s.fichiers_expires),
        ("pointage_boite_base_octets", s.octets_base),
        ("pointage_boite_boites", s.boites),
        (
            "pointage_boite_boites_pres_du_quota",
            s.boites_pres_du_quota,
        ),
        ("pointage_boite_abonnements_actifs", s.abonnements_actifs),
    ] {
        let _ = writeln!(t, "# TYPE {nom} gauge\n{nom} {v}");
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_de_statut() {
        assert_eq!(
            [200, 304, 404, 429, 507, 500].map(classe),
            ["2xx", "3xx", "4xx", "429", "507", "5xx"]
        );
    }

    #[test]
    fn rendu_cumule_les_paniers_et_n_a_que_des_modeles_de_route() {
        let m = LazyLock::force(&METRIQUES);
        m.compter("GET /test/{id}".into(), 200, Some(0.001));
        m.compter("GET /test/{id}".into(), 200, Some(0.2));
        m.compter("GET /test/{id}".into(), 429, Some(10.0));
        m.compter("GET /test/{id}/attendre".into(), 200, None);
        let t = m.rendre(&rendre_boite(&pointage_core::boite::Statistiques {
            boites: 3,
            ..Default::default()
        }));
        assert!(t.contains("pointage_requetes_total{route=\"GET /test/{id}\",statut=\"2xx\"} 2"));
        assert!(t.contains("pointage_requetes_total{route=\"GET /test/{id}\",statut=\"429\"} 1"));
        assert!(
            t.contains("pointage_duree_secondes_bucket{route=\"GET /test/{id}\",le=\"0.005\"} 1")
        );
        assert!(
            t.contains("pointage_duree_secondes_bucket{route=\"GET /test/{id}\",le=\"2.5\"} 2")
        );
        assert!(
            t.contains("pointage_duree_secondes_bucket{route=\"GET /test/{id}\",le=\"+Inf\"} 3")
        );
        assert!(!t.contains("pointage_duree_secondes_count{route=\"GET /test/{id}/attendre\"}"));
        assert!(t.contains("pointage_boite_boites 3"));
    }
}
