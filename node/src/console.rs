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
    /// Ce que le téléphone montre avant « Ouvrir » : qui a demandé, et quand.
    provenance: Provenance,
}

/// Navigateur qui a demandé un défi, montré sur le téléphone avant d'ouvrir la
/// console : un QR relayé depuis la page d'un autre se voit ainsi.
#[derive(Clone, Default)]
pub struct Provenance {
    pub appareil: String,
    /// Adresse du client, seulement si le proxy la transmet (POINTAGE_ENTETE_IP).
    pub ip: Option<String>,
    pub cree: i64,
}

/// « Chrome sous Windows » à partir du User-Agent ; jamais la chaîne brute.
pub fn appareil_du_navigateur(ua: &str) -> String {
    let navigateur = [
        ("Edg/", "Edge"),
        ("OPR/", "Opera"),
        ("SamsungBrowser/", "Samsung Internet"),
        ("Firefox/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .iter()
    .find(|(m, _)| ua.contains(m))
    .map_or("Navigateur inconnu", |(_, n)| n);
    let systeme = [
        ("Android", "Android"),
        ("iPhone", "iOS"),
        ("iPad", "iOS"),
        ("Windows", "Windows"),
        ("CrOS", "ChromeOS"),
        ("Mac OS X", "macOS"),
        ("Linux", "Linux"),
    ]
    .iter()
    .find(|(m, _)| ua.contains(m))
    .map(|(_, s)| *s);
    match systeme {
        Some(s) => format!("{navigateur} sous {s}"),
        None => navigateur.to_string(),
    }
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
    #[cfg(test)]
    pub fn nouveau_defi(&mut self, maintenant: i64) -> Result<(String, String), String> {
        self.nouveau_defi_de(maintenant, Provenance::default())
    }

    pub fn nouveau_defi_de(
        &mut self,
        maintenant: i64,
        provenance: Provenance,
    ) -> Result<(String, String), String> {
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
                provenance: Provenance {
                    cree: maintenant,
                    ..provenance
                },
            },
        );
        Ok((defi, secret))
    }

    /// Provenance d'un défi encore valable et pas encore signé.
    pub fn provenance(&mut self, defi: &str, maintenant: i64) -> Option<Provenance> {
        self.purger(maintenant);
        self.defis
            .get(defi)
            .filter(|d| d.accepte_par.is_none())
            .map(|d| d.provenance.clone())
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

/// Texte du QR de rattachement d'un nœud vierge : le code y voyage, pour que le
/// téléphone le rende au nœud avec le journal (version 2, amendement de l'ADR 0010).
pub fn texte_qr_rattachement(code: &str, origine: &str) -> String {
    format!("pointage-noeud:2:{code}:{origine}")
}

/// Alphabet du code de rattachement : 32 signes sans 0, O, 1 ni I, lisibles dans
/// un terminal ; 32 divise 256, donc aucun signe n'est favorisé.
const ALPHABET_CODE: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// Codes faux tolérés avant de fermer la fenêtre de rattachement.
pub const ESSAIS_RATTACHEMENT: u32 = 5;

/// Code que le nœud vierge écrit dans ses logs au démarrage. Sans lui, la première
/// personne qui atteint la page pendant la fenêtre pourrait prendre le nœud.
pub struct CodeRattachement {
    code: String,
    echecs: u32,
}

impl CodeRattachement {
    pub fn nouveau() -> Self {
        let mut b = [0u8; 6];
        use std::io::Read;
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut b))
            .expect("/dev/urandom");
        Self::depuis(
            b.iter()
                .map(|x| ALPHABET_CODE[(x % 32) as usize] as char)
                .collect(),
        )
    }

    fn depuis(code: String) -> Self {
        Self { code, echecs: 0 }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    /// Trop de codes faux : la fenêtre reste fermée jusqu'au redémarrage.
    pub fn epuise(&self) -> bool {
        self.echecs >= ESSAIS_RATTACHEMENT
    }

    pub fn verifier(&mut self, propose: &str) -> Result<(), &'static str> {
        if self.epuise() {
            return Err("trop de codes faux : redémarre le nœud");
        }
        let propose = propose.trim().to_ascii_uppercase();
        let egal = propose.len() == self.code.len()
            && propose
                .bytes()
                .zip(self.code.bytes())
                .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                == 0;
        if egal {
            return Ok(());
        }
        self.echecs += 1;
        Err(if self.epuise() {
            "trop de codes faux : redémarre le nœud"
        } else {
            "code du nœud faux"
        })
    }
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
    }

    #[test]
    fn provenance_d_un_defi() {
        let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36";
        assert_eq!(appareil_du_navigateur(ua), "Chrome sous Windows");
        let ua = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
        assert_eq!(appareil_du_navigateur(ua), "Firefox sous Linux");
        assert_eq!(appareil_du_navigateur(""), "Navigateur inconnu");
        let mut s = Sessions::default();
        let p = Provenance {
            appareil: "Firefox sous Linux".into(),
            ip: Some("203.0.113.24".into()),
            cree: 0,
        };
        let (d, _) = s.nouveau_defi_de(T, p).unwrap();
        let vue = s.provenance(&d, T + 8_000).unwrap();
        assert_eq!((vue.appareil.as_str(), vue.cree), ("Firefox sous Linux", T));
        s.accepter(&d, "cle", T + 9_000).unwrap();
        assert!(s.provenance(&d, T + 9_500).is_none(), "défi déjà signé");
        assert!(s.provenance("inconnu", T).is_none());
    }

    #[test]
    fn code_de_rattachement_cinq_essais() {
        let c = CodeRattachement::nouveau();
        assert_eq!(c.code().len(), 6);
        assert!(c.code().bytes().all(|b| ALPHABET_CODE.contains(&b)));
        let mut c = CodeRattachement::depuis("K7P2Q9".into());
        assert!(c.verifier(" k7p2q9 ").is_ok(), "casse et espaces ignorés");
        for _ in 0..4 {
            assert_eq!(c.verifier("AAAAAA"), Err("code du nœud faux"));
        }
        assert!(c.verifier("AAAAAA").is_err());
        assert!(c.epuise());
        assert!(c.verifier("K7P2Q9").is_err(), "fermé même avec le bon code");
        assert_eq!(
            texte_qr_rattachement("K7P2Q9", "https://exemple.fr"),
            "pointage-noeud:2:K7P2Q9:https://exemple.fr"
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
