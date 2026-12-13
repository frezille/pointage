//! Réveils UnifiedPush : après chaque dépôt, le nœud envoie un message
//! chiffré (RFC 8291) et signé VAPID (RFC 8292) à chaque téléphone abonné.
//! Le message ne porte aucun contenu utile (« 1 ») : le téléphone se réveille,
//! synchronise, puis décide lui-même de ce qu'il affiche.

use pointage_core::boite::{Abonnement, Boite};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use web_push_native::jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair};
use web_push_native::{Auth, WebPushBuilder, p256};

/// Au plus un réveil par boîte toutes les 5 secondes.
const INTERVALLE: Duration = Duration::from_secs(5);
/// Durée de vie du message chez le distributeur : 24 h (en-tête TTL).
const TTL_SECONDES: &str = "86400";
/// Délai maximal d'un envoi.
const DELAI_ENVOI: Duration = Duration::from_secs(10);
/// Validité de la signature VAPID : sous les 24 h maximales de la RFC 8292.
const VALIDITE_VAPID: Duration = Duration::from_secs(12 * 3600);
const ENDPOINT_MAX: usize = 512;

// ---------- base64url sans remplissage ----------
// Écrit ici pour ne pas ajouter de dépendance : le format est celui de
// UnifiedPush et de VAPID.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn base64url(octets: &[u8]) -> String {
    let mut s = String::new();
    for bloc in octets.chunks(3) {
        let v = (bloc[0] as u32) << 16
            | (*bloc.get(1).unwrap_or(&0) as u32) << 8
            | *bloc.get(2).unwrap_or(&0) as u32;
        for i in 0..=bloc.len() {
            s.push(ALPHABET[(v >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

pub fn de_base64url(texte: &str) -> Option<Vec<u8>> {
    let texte = texte.trim_end_matches('='); // certains distributeurs ajoutent le remplissage
    if texte.len() % 4 == 1 {
        return None;
    }
    let mut sortie = vec![];
    for bloc in texte.as_bytes().chunks(4) {
        let mut v = 0u32;
        for (i, c) in bloc.iter().enumerate() {
            let x = ALPHABET.iter().position(|a| a == c)? as u32;
            v |= x << (18 - 6 * i);
        }
        for i in 0..bloc.len() - 1 {
            sortie.push((v >> (16 - 8 * i)) as u8);
        }
    }
    Some(sortie)
}

// ---------- validation d'un abonnement (anti-SSRF) ----------

/// Hôte d'une URL de la forme `schéma://hôte[:port]/...` (sans l'analyser plus).
fn hote_de(url: &str) -> &str {
    let reste = url.split_once("://").map_or(url, |(_, r)| r);
    let autorite = reste.split(['/', '?', '#']).next().unwrap_or("");
    if let Some(v6) = autorite.strip_prefix('[') {
        return v6.split(']').next().unwrap_or("");
    }
    autorite.split(':').next().unwrap_or("")
}

fn v4_interdite(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || (o[0] == 100 && (64..128).contains(&o[1])) // partage d'adresses des opérateurs
        || o[0] == 0
}

fn v6_interdite(ip: Ipv6Addr) -> bool {
    let premier = ip.segments()[0];
    if let Some(v4) = ip.to_ipv4_mapped() {
        return v4_interdite(v4);
    }
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || premier & 0xfe00 == 0xfc00 // locale unique
        || premier & 0xffc0 == 0xfe80 // lien local
}

/// En test seulement, un faux endpoint peut écouter sur 127.0.0.1.
#[cfg(test)]
fn loopback_permis() -> bool {
    true
}
#[cfg(not(test))]
fn loopback_permis() -> bool {
    false
}

/// Une destination est acceptée si elle est en https, courte, sans identifiants,
/// et si son hôte n'est ni une adresse privée, ni loopback, ni lien local.
/// Limite connue : un nom de domaine qui pointe vers une adresse privée
/// (résolution DNS) n'est pas détecté ici.
pub fn endpoint_valide(endpoint: &str) -> bool {
    if endpoint.len() > ENDPOINT_MAX || endpoint.chars().any(|c| c.is_control() || c == ' ') {
        return false;
    }
    let http_test = loopback_permis() && endpoint.starts_with("http://");
    if !endpoint.starts_with("https://") && !http_test {
        return false;
    }
    let reste = endpoint.split_once("://").map_or("", |(_, r)| r);
    let autorite = reste.split(['/', '?', '#']).next().unwrap_or("");
    let hote = hote_de(endpoint).to_ascii_lowercase();
    if autorite.contains('@') || hote.is_empty() {
        return false;
    }
    let loopback_test = |ip: IpAddr| http_test && ip.is_loopback();
    if http_test && !hote.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()) {
        return false; // en test, http n'est permis que vers 127.0.0.1
    }
    if let Ok(ip) = hote.parse::<IpAddr>() {
        return loopback_test(ip)
            || match ip {
                IpAddr::V4(v4) => !v4_interdite(v4),
                IpAddr::V6(v6) => !v6_interdite(v6),
            };
    }
    if hote.contains(':') {
        return false; // IPv6 mal formée
    }
    // Les formes « 2130706433 » ou « 0x7f.1 » sont lues comme des IPv4 par le
    // résolveur : un dernier segment qui commence par un chiffre est refusé.
    let dernier = hote.trim_end_matches('.').rsplit('.').next().unwrap_or("");
    let numerique = dernier.starts_with(|c: char| c.is_ascii_digit());
    let local = hote == "localhost"
        || hote.ends_with(".localhost")
        || hote.ends_with(".local")
        || hote.ends_with(".internal")
        || !hote.contains('.');
    !(numerique || local)
}

/// Valide un corps `{endpoint, p256dh, auth}` : destination, puis clés du téléphone.
pub fn abonnement_valide(endpoint: &str, p256dh: &str, auth: &str) -> bool {
    endpoint_valide(endpoint)
        && de_base64url(p256dh).is_some_and(|k| p256::PublicKey::from_sec1_bytes(&k).is_ok())
        && de_base64url(auth).is_some_and(|a| a.len() == 16)
}

// ---------- clé VAPID ----------

/// Charge `<donnees>/vapid.cle`, ou la crée (droits 0600) au premier démarrage.
/// Le fichier contient la clé privée en base64url : c'est un secret.
pub fn charger_cle(donnees: &Path) -> Result<ES256KeyPair, String> {
    let chemin = donnees.join("vapid.cle");
    if let Ok(texte) = std::fs::read_to_string(&chemin) {
        let octets = de_base64url(texte.trim()).ok_or("vapid.cle illisible")?;
        return ES256KeyPair::from_bytes(&octets).map_err(|_| "vapid.cle invalide".to_string());
    }
    let cle = ES256KeyPair::generate();
    ecrire_secret(&chemin, &base64url(&cle.to_bytes()))?;
    Ok(cle)
}

fn ecrire_secret(chemin: &Path, texte: &str) -> Result<(), String> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options.open(chemin).map_err(|e| e.to_string())?;
    f.write_all(texte.as_bytes()).map_err(|e| e.to_string())
}

/// Clé publique VAPID (65 octets non compressés) en base64url.
pub fn cle_publique(cle: &ES256KeyPair) -> String {
    base64url(&cle.public_key().public_key().to_bytes_uncompressed())
}

// ---------- regroupement ----------

/// Décide quand envoyer : un seul réveil en attente par boîte, et au moins
/// 5 s depuis le précédent. Un dépôt qui arrive pendant l'attente est couvert
/// par ce réveil, un dépôt qui arrive après l'envoi en déclenche un nouveau.
#[derive(Default)]
pub struct Regroupeur {
    dernier: HashMap<String, Instant>,
    en_attente: HashSet<String>,
}

impl Regroupeur {
    /// `Some(attente)` : à envoyer dans `attente`. `None` : déjà prévu.
    pub fn planifier(&mut self, boite: &str, maintenant: Instant) -> Option<Duration> {
        if !self.en_attente.insert(boite.to_string()) {
            return None;
        }
        let ecoule = self
            .dernier
            .get(boite)
            .map_or(INTERVALLE, |t| maintenant.saturating_duration_since(*t));
        Some(INTERVALLE.saturating_sub(ecoule))
    }

    /// À appeler au moment d'envoyer : un nouveau dépôt replanifiera.
    pub fn envoye(&mut self, boite: &str, maintenant: Instant) {
        self.en_attente.remove(boite);
        self.dernier.insert(boite.to_string(), maintenant);
    }
}

// ---------- envoi ----------

pub struct Reveil {
    cle: ES256KeyPair,
    sub: String,
    regroupeur: Mutex<Regroupeur>,
}

impl Reveil {
    pub fn nouveau(cle: ES256KeyPair, sub: String) -> Self {
        Self {
            cle,
            sub,
            regroupeur: Mutex::new(Regroupeur::default()),
        }
    }

    pub fn cle_publique(&self) -> String {
        cle_publique(&self.cle)
    }

    /// Appelé après un dépôt réussi : programme l'envoi en tâche de fond.
    /// Doit être appelé depuis le runtime tokio.
    pub fn signaler(self: &Arc<Self>, boite: &Arc<Boite>, id: &str) {
        let attente = self
            .regroupeur
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .planifier(id, Instant::now());
        let Some(attente) = attente else { return };
        let (reveil, boite, id) = (Arc::clone(self), Arc::clone(boite), id.to_string());
        tokio::spawn(async move {
            tokio::time::sleep(attente).await;
            reveil
                .regroupeur
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .envoye(&id, Instant::now());
            // ureq est bloquant : hors des threads du runtime.
            let _ = tokio::task::spawn_blocking(move || reveil.envoyer_a_tous(&boite, &id)).await;
        });
    }

    fn envoyer_a_tous(&self, boite: &Boite, id: &str) {
        let Ok(abonnements) = boite.abonnements_actifs(id) else {
            return;
        };
        let agent = agent();
        for a in abonnements {
            // Un endpoint, une clé ou un envoi en échec n'empêche pas les autres.
            match self.envoyer(&agent, &a) {
                Ok(404) | Ok(410) => {
                    crate::metriques::METRIQUES
                        .reveils_retires
                        .fetch_add(1, Relaxed);
                    let _ = boite.retirer_abonnement(a.rang);
                    crate::log(format_args!(
                        "réveil {} : abonnement retiré",
                        hote_de(&a.endpoint)
                    ));
                }
                Ok(statut) if !(200..300).contains(&statut) => {
                    crate::metriques::METRIQUES
                        .reveils_echecs
                        .fetch_add(1, Relaxed);
                    crate::log(format_args!(
                        "réveil {} : statut {statut}",
                        hote_de(&a.endpoint)
                    ));
                }
                Ok(_) => {
                    crate::metriques::METRIQUES.reveils_ok.fetch_add(1, Relaxed);
                }
                Err(()) => {
                    crate::metriques::METRIQUES
                        .reveils_echecs
                        .fetch_add(1, Relaxed);
                    crate::log(format_args!("réveil {} : échec", hote_de(&a.endpoint)))
                }
            }
        }
    }

    /// Envoie « 1 », chiffré, à un abonnement ; renvoie le statut HTTP.
    fn envoyer(&self, agent: &ureq::Agent, a: &Abonnement) -> Result<u16, ()> {
        let mut requete = self.requete(a, b"1".to_vec())?;
        let entetes = requete.headers_mut();
        entetes.insert("TTL", ureq::http::HeaderValue::from_static(TTL_SECONDES));
        entetes.insert("Urgency", ureq::http::HeaderValue::from_static("high"));
        let reponse = agent.run(requete).map_err(|_| ())?;
        Ok(reponse.status().as_u16())
    }

    /// Requête de push complète (corps chiffré, en-têtes, signature VAPID).
    fn requete(
        &self,
        a: &Abonnement,
        message: Vec<u8>,
    ) -> Result<ureq::http::Request<Vec<u8>>, ()> {
        let public = de_base64url(&a.p256dh)
            .and_then(|k| p256::PublicKey::from_sec1_bytes(&k).ok())
            .ok_or(())?;
        let auth: Auth = de_base64url(&a.auth)
            .and_then(|v| v.try_into().ok())
            .ok_or(())?;
        WebPushBuilder::new(a.endpoint.parse().map_err(|_| ())?, public, auth)
            .with_valid_duration(VALIDITE_VAPID)
            .with_vapid(&self.cle, &self.sub)
            .build(message)
            .map_err(|_| ())
    }
}

/// Client sortant : délai de 10 s, aucune redirection (une redirection
/// pourrait mener vers une adresse interne).
fn agent() -> ureq::Agent {
    let base = ureq::Agent::config_builder()
        .timeout_global(Some(DELAI_ENVOI))
        .max_redirects(0)
        .http_status_as_error(false);
    // En test, un éventuel proxy d'environnement ne doit pas détourner 127.0.0.1.
    #[cfg(test)]
    let base = base.proxy(None);
    base.build().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use web_push_native::p256::elliptic_curve::Generate;

    #[test]
    fn base64url_aller_retour() {
        for n in 0..40u8 {
            let v: Vec<u8> = (0..n)
                .map(|i| i.wrapping_mul(37).wrapping_add(250))
                .collect();
            assert_eq!(de_base64url(&base64url(&v)).unwrap(), v);
        }
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(de_base64url("a"), None);
        assert_eq!(de_base64url("a+b="), None);
        assert_eq!(de_base64url("-_8="), Some(vec![0xfb, 0xff]));
    }

    #[test]
    fn destinations_acceptees_et_refusees() {
        for ok in [
            "https://ntfy.exemple.fr/up123?up=1",
            "https://ntfy.exemple.fr:8443/x",
            "https://8.8.8.8/x",
            "http://127.0.0.1:9/x", // loopback permis en test seulement
        ] {
            assert!(endpoint_valide(ok), "{ok}");
        }
        for ko in [
            "http://ntfy.exemple.fr/x",
            "ftp://ntfy.exemple.fr/x",
            "https://",
            "https://user@ntfy.exemple.fr/x",
            "https://localhost/x",
            "https://machine/x",
            "https://10.0.0.1/x",
            "https://192.168.1.5/x",
            "https://172.16.0.1/x",
            "https://169.254.169.254/latest",
            "https://100.64.0.1/x",
            "https://0.0.0.0/x",
            "https://[::1]/x",
            "https://[fe80::1]/x",
            "https://[fd00::1]/x",
            "https://[::ffff:10.0.0.1]/x",
            "https://2130706433/x",
            "https://0x7f.1/x",
            "https://127.1/x",
            "https://imprimante.local/x",
            "https://a.internal/x",
            "https://exemple.fr/ x",
        ] {
            assert!(!endpoint_valide(ko), "{ko}");
        }
        let long = format!("https://exemple.fr/{}", "a".repeat(512));
        assert!(!endpoint_valide(&long));
    }

    #[test]
    fn regroupement_un_reveil_par_cinq_secondes() {
        let mut r = Regroupeur::default();
        let t0 = Instant::now();
        assert_eq!(
            r.planifier("a", t0),
            Some(Duration::ZERO),
            "premier : tout de suite"
        );
        assert_eq!(r.planifier("a", t0), None, "déjà prévu");
        assert_eq!(r.planifier("b", t0), Some(Duration::ZERO), "autre boîte");
        r.envoye("a", t0);
        let t1 = t0 + Duration::from_secs(2);
        assert_eq!(
            r.planifier("a", t1),
            Some(Duration::from_secs(3)),
            "attend la fin des 5 s"
        );
        r.envoye("a", t1 + Duration::from_secs(3));
        let t2 = t0 + Duration::from_secs(60);
        assert_eq!(r.planifier("a", t2), Some(Duration::ZERO));
    }

    #[test]
    fn cle_vapid_creee_puis_relue() {
        let d = std::env::temp_dir().join(format!("pointage-vapid-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = charger_cle(&d).unwrap();
        let b = charger_cle(&d).unwrap();
        assert_eq!(cle_publique(&a), cle_publique(&b));
        assert_eq!(de_base64url(&cle_publique(&a)).unwrap().len(), 65);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(d.join("vapid.cle")).unwrap();
            assert_eq!(m.permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn message_chiffre_se_dechiffre_avec_la_cle_du_telephone() {
        let tel = p256::SecretKey::generate();
        let auth: Auth = [7; 16];
        let a = Abonnement {
            rang: 1,
            endpoint: "https://ntfy.exemple.fr/up".into(),
            p256dh: base64url(&tel.public_key().to_sec1_bytes()),
            auth: base64url(&auth),
        };
        let reveil = Reveil::nouveau(ES256KeyPair::generate(), "mailto:admin@exemple.fr".into());
        let requete = reveil.requete(&a, b"1".to_vec()).unwrap();
        let h = requete.headers();
        assert_eq!(h["content-encoding"], "aes128gcm");
        assert!(h["authorization"].to_str().unwrap().starts_with("vapid t="));
        let clair = web_push_native::decrypt(requete.into_body(), &tel, &auth).unwrap();
        assert_eq!(clair, b"1");
    }
}
