//! Console web du nœud (ADR 0009) : lecture et export, sans aucune écriture
//! dans le journal. Le navigateur ne garde aucune clé : un responsable ouvre la
//! session en signant, avec son téléphone, un défi affiché en QR.
//!
//! Défis et sessions vivent en mémoire : un redémarrage du nœud déconnecte tout
//! le monde, ce qui est voulu (rien de secret n'est écrit sur le disque).

use std::collections::HashMap;

use pointage_core::journal::sha256_hex;

/// Durée de validité d'un défi affiché en QR.
pub const DUREE_DEFI_MS: i64 = 60_000;
/// Durée d'une session de console.
pub const DUREE_SESSION_MS: i64 = 12 * 3_600_000;
/// Plafonds contre l'épuisement de la mémoire.
const DEFIS_MAX: usize = 100;
const SESSIONS_MAX: usize = 50;
/// Fenêtre de rattachement par QR d'un nœud vierge, après son démarrage (ADR 0010).
pub const FENETRE_RATTACHEMENT_MS: i64 = 10 * 60_000;
/// Nom du cookie de session.
pub const COOKIE: &str = "pointage_console";

struct Defi {
    /// SHA-256 du secret gardé par le navigateur qui a demandé le défi.
    secret_hash: String,
    expire: i64,
    /// Clé de l'appareil qui a signé le défi.
    accepte_par: Option<String>,
}

pub struct Session {
    pub cle: String,
    pub cree: i64,
    pub expire: i64,
}

#[derive(Default)]
pub struct Sessions {
    defis: HashMap<String, Defi>,
    /// Indexées par le SHA-256 du jeton : le jeton lui-même n'est gardé nulle part.
    sessions: HashMap<String, Session>,
}

fn aleatoire_hex<const N: usize>() -> String {
    let mut b = [0u8; N];
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .expect("/dev/urandom");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Identifiant court d'une session, montré dans la console (8 caractères du hash).
pub fn id_court(hash_jeton: &str) -> &str {
    hash_jeton.get(..8).unwrap_or(hash_jeton)
}

impl Sessions {
    fn purger(&mut self, maintenant: i64) {
        self.defis.retain(|_, d| d.expire > maintenant);
        self.sessions.retain(|_, s| s.expire > maintenant);
    }

    /// Nouveau défi : renvoie (défi, secret). Le défi va dans le QR, le secret
    /// reste dans le navigateur : quelqu'un qui photographie l'écran ne peut
    /// pas récupérer la session à sa place.
    pub fn nouveau_defi(&mut self, maintenant: i64) -> Result<(String, String), String> {
        self.purger(maintenant);
        if self.defis.len() >= DEFIS_MAX {
            return Err("trop de connexions en attente, réessaie dans une minute".into());
        }
        // 128 bits suffisent à un défi de 60 s, et gardent le QR lisible de loin.
        let (defi, secret) = (aleatoire_hex::<16>(), aleatoire_hex::<32>());
        self.defis.insert(
            defi.clone(),
            Defi {
                secret_hash: sha256_hex(secret.as_bytes()),
                expire: maintenant + DUREE_DEFI_MS,
                accepte_par: None,
            },
        );
        Ok((defi, secret))
    }

    /// Un responsable a signé le défi depuis son téléphone. Le rôle est vérifié
    /// par l'appelant, qui a le journal.
    pub fn accepter(&mut self, defi: &str, cle: &str, maintenant: i64) -> Result<(), String> {
        self.purger(maintenant);
        let d = self
            .defis
            .get_mut(defi)
            .ok_or("code expiré : rafraîchis la page de l'ordinateur")?;
        if d.accepte_par.is_some() {
            return Err("code déjà utilisé".into());
        }
        d.accepte_par = Some(cle.to_string());
        Ok(())
    }

    /// Le navigateur réclame sa session. `Ok(None)` : pas encore scanné.
    /// En cas de succès, le défi est consommé et le jeton renvoyé une seule fois.
    pub fn retirer(
        &mut self,
        defi: &str,
        secret: &str,
        maintenant: i64,
    ) -> Result<Option<(String, String)>, String> {
        self.purger(maintenant);
        let d = self.defis.get(defi).ok_or("code expiré")?;
        if d.secret_hash != sha256_hex(secret.as_bytes()) {
            return Err("code expiré".into());
        }
        let Some(cle) = d.accepte_par.clone() else {
            return Ok(None);
        };
        if self.sessions.len() >= SESSIONS_MAX {
            return Err("trop de sessions ouvertes".into());
        }
        self.defis.remove(defi);
        let jeton = aleatoire_hex::<32>();
        self.sessions.insert(
            sha256_hex(jeton.as_bytes()),
            Session {
                cle: cle.clone(),
                cree: maintenant,
                expire: maintenant + DUREE_SESSION_MS,
            },
        );
        Ok(Some((jeton, cle)))
    }

    /// Clé de l'appareil derrière un jeton de session encore valable.
    pub fn session(&mut self, jeton: &str, maintenant: i64) -> Option<(String, &Session)> {
        self.purger(maintenant);
        let h = sha256_hex(jeton.as_bytes());
        let s = self.sessions.get(&h)?;
        Some((h, s))
    }

    pub fn fermer(&mut self, hash_jeton: &str) {
        self.sessions.remove(hash_jeton);
    }

    /// Ferme une session d'après son identifiant court. Faux si inconnue.
    pub fn fermer_id(&mut self, id: &str) -> bool {
        let avant = self.sessions.len();
        self.sessions.retain(|h, _| id_court(h) != id);
        avant != self.sessions.len()
    }

    /// (hash du jeton, session) de toutes les sessions ouvertes, plus récentes d'abord.
    pub fn liste(&mut self, maintenant: i64) -> Vec<(&String, &Session)> {
        self.purger(maintenant);
        let mut l: Vec<_> = self.sessions.iter().collect();
        l.sort_by_key(|(_, s)| -s.cree);
        l
    }
}

/// Valeur du cookie de session dans l'en-tête Cookie, s'il y en a un.
pub fn jeton_du_cookie(entete: &str) -> Option<&str> {
    entete
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v)
        .filter(|v| !v.is_empty())
}

/// Cookie de session : invisible du JavaScript, HTTPS seulement, jamais envoyé
/// depuis un autre site, limité aux routes de la console.
pub fn cookie(jeton: &str) -> String {
    format!(
        "{COOKIE}={jeton}; HttpOnly; Secure; SameSite=Strict; Path=/api/console; Max-Age={}",
        DUREE_SESSION_MS / 1000
    )
}

/// Cookie qui efface la session côté navigateur.
pub fn cookie_efface() -> String {
    format!("{COOKIE}=; HttpOnly; Secure; SameSite=Strict; Path=/api/console; Max-Age=0")
}

/// Texte du QR : version, début de la clé du nœud et défi. Le téléphone refuse
/// un QR qui ne vient pas du nœud de son entreprise ; il envoie de toute façon
/// sa signature à son propre nœud, qui seul connaît le défi.
pub fn texte_qr(cle_noeud: &str, defi: &str) -> String {
    let debut = cle_noeud.get(..16).unwrap_or(cle_noeud);
    format!("pointage-console:1:{debut}:{defi}")
}

/// Le rattachement par QR n'est possible que peu après le démarrage du nœud vierge :
/// sans secret transmis à part, le premier qui atteint la page pourrait le prendre.
pub fn fenetre_ouverte(demarrage: i64, maintenant: i64) -> bool {
    maintenant >= demarrage && maintenant - demarrage < FENETRE_RATTACHEMENT_MS
}

/// Adresse du nœud telle que la page la voit (location.origin), mise dans le QR de
/// rattachement. HTTPS, ou HTTP sur la machine elle-même pour le développement.
pub fn origine_valide(o: &str) -> bool {
    let hote = o
        .strip_prefix("https://")
        .or_else(|| {
            o.strip_prefix("http://")
                .filter(|h| h.starts_with("localhost") || h.starts_with("127.0.0.1"))
        })
        .unwrap_or("");
    !hote.is_empty()
        && o.len() <= 200
        && hote
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c))
}

/// Texte du QR de rattachement d'un nœud vierge.
pub fn texte_qr_rattachement(origine: &str) -> String {
    format!("pointage-noeud:1:{origine}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_000_000;

    #[test]
    fn defi_accepte_donne_une_session_une_seule_fois() {
        let mut s = Sessions::default();
        let (d, secret) = s.nouveau_defi(T).unwrap();
        assert_eq!(
            s.retirer(&d, &secret, T + 1).unwrap(),
            None,
            "pas encore scanné"
        );
        s.accepter(&d, "cle", T + 2).unwrap();
        let (jeton, cle) = s.retirer(&d, &secret, T + 3).unwrap().unwrap();
        assert_eq!(cle, "cle");
        assert!(s.session(&jeton, T + 4).is_some());
        assert!(s.retirer(&d, &secret, T + 5).is_err(), "défi consommé");
    }

    #[test]
    fn secret_faux_refuse() {
        let mut s = Sessions::default();
        let (d, _) = s.nouveau_defi(T).unwrap();
        s.accepter(&d, "cle", T).unwrap();
        assert!(s.retirer(&d, "photo de l'écran", T).is_err());
    }

    #[test]
    fn defi_expire_refuse() {
        let mut s = Sessions::default();
        let (d, secret) = s.nouveau_defi(T).unwrap();
        assert!(s.accepter(&d, "cle", T + DUREE_DEFI_MS).is_err());
        assert!(s.retirer(&d, &secret, T + DUREE_DEFI_MS).is_err());
    }

    #[test]
    fn defi_signe_deux_fois_refuse() {
        let mut s = Sessions::default();
        let (d, _) = s.nouveau_defi(T).unwrap();
        s.accepter(&d, "a", T).unwrap();
        assert!(s.accepter(&d, "b", T).is_err());
    }

    #[test]
    fn session_expire_apres_douze_heures() {
        let mut s = Sessions::default();
        let (d, secret) = s.nouveau_defi(T).unwrap();
        s.accepter(&d, "cle", T).unwrap();
        let (jeton, _) = s.retirer(&d, &secret, T).unwrap().unwrap();
        assert!(s.session(&jeton, T + DUREE_SESSION_MS - 1).is_some());
        assert!(s.session(&jeton, T + DUREE_SESSION_MS).is_none());
    }

    #[test]
    fn fermer_une_session_par_son_id_court() {
        let mut s = Sessions::default();
        let (d, secret) = s.nouveau_defi(T).unwrap();
        s.accepter(&d, "cle", T).unwrap();
        let (jeton, _) = s.retirer(&d, &secret, T).unwrap().unwrap();
        let id = id_court(&sha256_hex(jeton.as_bytes())).to_string();
        assert!(!s.fermer_id("inconnu"));
        assert!(s.fermer_id(&id));
        assert!(s.session(&jeton, T).is_none());
    }

    #[test]
    fn plafond_de_defis() {
        let mut s = Sessions::default();
        for _ in 0..DEFIS_MAX {
            s.nouveau_defi(T).unwrap();
        }
        assert!(s.nouveau_defi(T).is_err());
        assert!(
            s.nouveau_defi(T + DUREE_DEFI_MS).is_ok(),
            "purgés à l'expiration"
        );
    }

    #[test]
    fn fenetre_de_rattachement_de_dix_minutes() {
        assert!(fenetre_ouverte(T, T));
        assert!(fenetre_ouverte(T, T + FENETRE_RATTACHEMENT_MS - 1));
        assert!(!fenetre_ouverte(T, T + FENETRE_RATTACHEMENT_MS));
        assert!(!fenetre_ouverte(T, T - 1), "horloge reculée");
    }

    #[test]
    fn origines_acceptees() {
        assert!(origine_valide("https://exemple.fr"));
        assert!(origine_valide("https://exemple.fr:8443"));
        assert!(origine_valide("http://localhost:8080"));
        assert!(origine_valide("http://127.0.0.1:8080"));
        assert!(!origine_valide("http://exemple.fr"));
        assert!(!origine_valide("https://"));
        assert!(!origine_valide("https://exemple.fr/chemin"));
        assert!(!origine_valide("https://a@exemple.fr"));
        assert!(!origine_valide("javascript:alert(1)"));
        assert_eq!(
            texte_qr_rattachement("https://exemple.fr"),
            "pointage-noeud:1:https://exemple.fr"
        );
    }

    #[test]
    fn texte_du_qr() {
        let t = texte_qr(&"ab".repeat(32), "0123");
        assert_eq!(t, format!("pointage-console:1:{}:0123", "ab".repeat(8)));
    }

    #[test]
    fn lecture_du_cookie() {
        assert_eq!(
            jeton_du_cookie("a=1; pointage_console=abc; b=2"),
            Some("abc")
        );
        assert_eq!(jeton_du_cookie("pointage_console="), None);
        assert_eq!(jeton_du_cookie("autre=abc"), None);
        assert!(cookie("x").contains("HttpOnly; Secure; SameSite=Strict"));
    }
}
