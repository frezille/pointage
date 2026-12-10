//! Journal signé : stockage SQLite, vérification, règles d'admission.
//!
//! Format d'un événement (la « charge ») : texte JSON signé tel quel.
//! { "v":2, "auteur":"<clé pub hex>", "seq":n, "prec":"<hash hex>"|null,
//!   "ts":<heure du téléphone, ms>, "type":"…", "corps":{…} }
//! hash = SHA-256(charge). Chaque auteur a sa propre chaîne (seq, prec).
//!
//! Le nœud est un pair muet (ADR 0002) : toute autorité vient des appareils.
//! Un appareil crée l'entreprise (genèse), un responsable signe les invitations,
//! chaque nouveau membre signe sa propre adhésion en révélant le code. Le nœud
//! vérifie et archive ; il rejoint l'entreprise comme les autres, par invitation.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn aleatoire<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .expect("/dev/urandom");
    b
}

pub fn sha256_hex(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

pub fn verifier_sig(cle_hex: &str, msg: &[u8], sig_hex: &str) -> Result<(), String> {
    let cle: [u8; 32] = hex::decode(cle_hex)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or("clé invalide")?;
    let sig: [u8; 64] = hex::decode(sig_hex)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or("signature mal formée")?;
    let vk = VerifyingKey::from_bytes(&cle).map_err(|_| "clé invalide")?;
    vk.verify_strict(msg, &Signature::from_bytes(&sig))
        .map_err(|_| "signature invalide".to_string())
}

pub const POINTAGES: [&str; 7] = [
    "depart",
    "arrivee_site",
    "debut_pause",
    "fin_pause",
    "fin_travail",
    "depart_site",
    "arrivee",
];
const LIEUX: [&str; 4] = ["atelier", "domicile", "chantier", "autre"];

pub struct Journal {
    db: Connection,
    cle: SigningKey,
    dossier: std::path::PathBuf,
    /// Vrai seulement pendant `adopter` : la seule fenêtre où une genèse est admise.
    adoption: bool,
}

/// Versions de format admises pour un nouvel événement. La v1 (entreprise et
/// membres signés par le nœud) reste lisible par `verifier_tout`.
const VERSION: i64 = 2;
const ROLES_INVITES: [&str; 3] = ["responsable", "technicien", "noeud"];

/// Un code se saisit à la main : casse et espaces ne comptent pas.
pub fn normaliser_code(code: &str) -> String {
    code.trim().to_uppercase()
}

fn texte_valide(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.len() <= max)
}

impl Journal {
    pub fn ouvrir(dossier: &Path) -> Result<Self, String> {
        let chemin_cle = dossier.join("noeud.cle");
        let graine: [u8; 32] = if chemin_cle.exists() {
            std::fs::read(&chemin_cle)
                .map_err(|e| e.to_string())?
                .try_into()
                .map_err(|_| "noeud.cle corrompue")?
        } else {
            let g = aleatoire::<32>();
            std::fs::write(&chemin_cle, g).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    std::fs::set_permissions(&chemin_cle, std::fs::Permissions::from_mode(0o600));
            }
            g
        };
        let db = Connection::open(dossier.join("journal.sqlite")).map_err(|e| e.to_string())?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS evenements (
               rang INTEGER PRIMARY KEY AUTOINCREMENT,
               hash TEXT NOT NULL UNIQUE, auteur TEXT NOT NULL, seq INTEGER NOT NULL,
               type TEXT NOT NULL, charge TEXT NOT NULL, sig TEXT NOT NULL, recu_le INTEGER NOT NULL,
               UNIQUE(auteur, seq));
             CREATE TABLE IF NOT EXISTS membres (
               cle TEXT PRIMARY KEY, nom TEXT NOT NULL, role TEXT NOT NULL, depuis INTEGER NOT NULL);
             -- Index dérivé des événements « invitation » : retrouver une invitation par le
             -- hash de son code et savoir si elle a servi. Le journal reste la référence.
             CREATE TABLE IF NOT EXISTS invitations (
               code_hash TEXT PRIMARY KEY, hash TEXT NOT NULL UNIQUE, role TEXT NOT NULL,
               expire INTEGER NOT NULL, utilisee_par TEXT);
             -- Le journal est en ajout seul : toute modification ou suppression est refusée.
             CREATE TRIGGER IF NOT EXISTS pas_de_modif BEFORE UPDATE ON evenements
               BEGIN SELECT RAISE(ABORT, 'journal en ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS pas_de_suppr BEFORE DELETE ON evenements
               BEGIN SELECT RAISE(ABORT, 'journal en ajout seul'); END;",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            db,
            cle: SigningKey::from_bytes(&graine),
            dossier: dossier.to_path_buf(),
            adoption: false,
        })
    }

    pub fn cle_publique(&self) -> String {
        hex::encode(self.cle.verifying_key().to_bytes())
    }

    fn dernier(&self, auteur: &str) -> Result<Option<(i64, String)>, String> {
        self.db
            .query_row(
                "SELECT seq, hash FROM evenements WHERE auteur=?1 ORDER BY seq DESC LIMIT 1",
                [auteur],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Le nœud signe et ajoute un événement à sa propre chaîne.
    fn emettre(&mut self, type_: &str, corps: Value) -> Result<String, String> {
        let auteur = self.cle_publique();
        let (seq, prec) = match self.dernier(&auteur)? {
            Some((s, h)) => (s + 1, Value::String(h)),
            None => (0, Value::Null),
        };
        let charge = json!({"v":VERSION,"auteur":auteur,"seq":seq,"prec":prec,"ts":now_ms(),"type":type_,"corps":corps})
            .to_string();
        let sig = hex::encode(self.cle.sign(charge.as_bytes()).to_bytes());
        Ok(self.ajouter(&charge, &sig)?["hash"]
            .as_str()
            .unwrap()
            .to_string())
    }

    /// Identifiant stable de l'entreprise : hash de son tout premier événement
    /// « entreprise ». Indépendant du nœud et de son adresse (voir ADR 0001).
    pub fn id_entreprise(&self) -> Result<Option<String>, String> {
        self.db
            .query_row(
                "SELECT hash FROM evenements WHERE type='entreprise' ORDER BY rang LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn entreprise(&self) -> Result<Option<String>, String> {
        let charge: Option<String> = self
            .db
            .query_row(
                "SELECT charge FROM evenements WHERE type='entreprise' ORDER BY rang DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(charge.and_then(|c| {
            serde_json::from_str::<Value>(&c).ok()?["corps"]["nom"]
                .as_str()
                .map(String::from)
        }))
    }

    pub fn role(&self, cle: &str) -> Result<Option<String>, String> {
        self.db
            .query_row("SELECT role FROM membres WHERE cle=?1", [cle], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Nœud vierge : adopte l'entreprise dont la genèse arrive avec une invitation
    /// « noeud » qui correspond au code configuré, puis signe sa propre adhésion.
    /// Tout ou rien : en cas d'échec, rien n'est écrit.
    pub fn adopter(&mut self, lot: &[(String, String)], code: &str) -> Result<Vec<Value>, String> {
        if self.entreprise()?.is_some() {
            return Err("nœud déjà rattaché à une entreprise".into());
        }
        let evs: Vec<Value> = lot
            .iter()
            .map(|(c, _)| serde_json::from_str(c).unwrap_or_default())
            .collect();
        let genese = evs
            .first()
            .filter(|e| e["type"] == "entreprise" && e["seq"] == 0)
            .ok_or("nœud vierge : il attend la genèse de l'entreprise")?;
        let code = normaliser_code(code);
        let code_hash = sha256_hex(code.as_bytes());
        let invitee = evs.iter().any(|e| {
            e["type"] == "invitation"
                && e["auteur"] == genese["auteur"]
                && e["corps"]["role"] == "noeud"
                && e["corps"]["code_hash"] == code_hash.as_str()
        });
        if !invitee {
            return Err("nœud vierge : pas d'invitation pour ce nœud (POINTAGE_INVITATION)".into());
        }
        self.db
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|e| e.to_string())?;
        self.adoption = true;
        let res = self.adopter_dans_transaction(lot, &code);
        self.adoption = false;
        let fin = if res.is_ok() { "COMMIT" } else { "ROLLBACK" };
        self.db.execute_batch(fin).map_err(|e| e.to_string())?;
        res
    }

    fn adopter_dans_transaction(
        &mut self,
        lot: &[(String, String)],
        code: &str,
    ) -> Result<Vec<Value>, String> {
        let mut acquis = vec![];
        for (charge, sig) in lot {
            acquis.push(self.ajouter(charge, sig)?);
        }
        self.emettre("membre", json!({ "code": code, "nom": "nœud" }))?;
        Ok(acquis)
    }

    fn charge_de(&self, hash: &str) -> Result<Option<Value>, String> {
        let c: Option<String> = self
            .db
            .query_row("SELECT charge FROM evenements WHERE hash=?1", [hash], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(c.and_then(|c| serde_json::from_str(&c).ok()))
    }

    /// Vérifie et ajoute un événement. Renvoie l'accusé {hash, rang, recu_le}.
    pub fn ajouter(&mut self, charge: &str, sig: &str) -> Result<Value, String> {
        let hash = sha256_hex(charge.as_bytes());
        if let Some((rang, recu)) = self
            .db
            .query_row(
                "SELECT rang, recu_le FROM evenements WHERE hash=?1",
                [&hash],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
        {
            return Ok(json!({ "hash": hash, "rang": rang, "recu_le": recu }));
        }
        if charge.len() > 64 * 1024 {
            return Err("événement trop gros".into());
        }
        let ev: Value = serde_json::from_str(charge).map_err(|_| "charge JSON invalide")?;
        let auteur = ev["auteur"].as_str().ok_or("auteur manquant")?;
        verifier_sig(auteur, charge.as_bytes(), sig)?;
        if ev["v"] != VERSION {
            return Err(format!("version de format inconnue ({VERSION} attendue)"));
        }
        let seq = ev["seq"].as_i64().ok_or("seq manquant")?;
        let ts = ev["ts"].as_i64().ok_or("ts manquant")?;
        let type_ = ev["type"].as_str().ok_or("type manquant")?;
        let corps = &ev["corps"];

        // Chaîne de l'auteur : pas de trou, pas de fourche.
        let (seq_attendu, prec_attendu) = match self.dernier(auteur)? {
            Some((s, h)) => (s + 1, Value::String(h)),
            None => (0, Value::Null),
        };
        if seq != seq_attendu || ev["prec"] != prec_attendu {
            return Err(format!(
                "chaîne rompue pour {auteur} : seq {seq} reçu, {seq_attendu} attendu"
            ));
        }

        let role = self.role(auteur)?;
        let genese = type_ == "entreprise" && self.entreprise()?.is_none();
        let adhesion = type_ == "membre" && role.is_none();
        if role.is_none() && !genese && !adhesion {
            return Err("auteur inconnu de ce nœud".into());
        }
        let responsable = role.as_deref() == Some("responsable");
        // Un nœud est membre pour lire et relayer, jamais pour pointer.
        let terrain = matches!(role.as_deref(), Some("responsable" | "technicien"));
        let mut role_invite = None;

        match type_ {
            "entreprise" if genese => {
                if !self.adoption {
                    return Err("nœud pas encore rattaché à une entreprise".into());
                }
                if seq != 0 {
                    return Err("genèse : premier événement de son auteur".into());
                }
                texte_valide(&corps["nom"], 120).ok_or("genèse : nom d'entreprise requis")?;
                texte_valide(&corps["responsable"], 80).ok_or("genèse : prénom requis")?;
            }
            "entreprise" if responsable => {
                texte_valide(&corps["nom"], 120).ok_or("entreprise : nom requis")?;
            }
            "invitation" if responsable => {
                let h = corps["code_hash"].as_str().unwrap_or("");
                if h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("invitation : code_hash invalide".into());
                }
                if !ROLES_INVITES.contains(&corps["role"].as_str().unwrap_or("")) {
                    return Err("invitation : rôle inconnu".into());
                }
                if !corps["expire"].is_i64() {
                    return Err("invitation : expiration requise".into());
                }
                if self.invitation(h)?.is_some() {
                    return Err("invitation : code déjà utilisé par une autre invitation".into());
                }
            }
            "membre" if adhesion => {
                if seq != 0 {
                    return Err("adhésion : premier événement de son auteur".into());
                }
                texte_valide(&corps["nom"], 80).ok_or("adhésion : prénom requis")?;
                let code = normaliser_code(corps["code"].as_str().unwrap_or(""));
                let (role, expire, utilisee) = self
                    .invitation(&sha256_hex(code.as_bytes()))?
                    .ok_or("code d'invitation inconnu")?;
                if utilisee.is_some() {
                    return Err("code déjà utilisé".into());
                }
                if expire < now_ms() {
                    return Err("code expiré".into());
                }
                role_invite = Some(role);
            }
            "canal.creation" if responsable => {
                if corps["client"].as_str().unwrap_or("").trim().is_empty() {
                    return Err("canal : client requis".into());
                }
            }
            "canal.cloture" | "canal.reouverture" if responsable => {
                let c = self.charge_de(corps["canal"].as_str().unwrap_or(""))?;
                if c.map(|c| c["type"] != "canal.creation").unwrap_or(true) {
                    return Err("canal inconnu".into());
                }
            }
            "pointage" if terrain => {
                let quoi = corps["evenement"].as_str().unwrap_or("");
                if !POINTAGES.contains(&quoi) {
                    return Err(format!("pointage inconnu : {quoi}"));
                }
                if matches!(quoi, "depart" | "depart_site")
                    && !LIEUX.contains(&corps["lieu"].as_str().unwrap_or(""))
                {
                    return Err("départ : lieu requis (atelier, domicile, chantier, autre)".into());
                }
                let c = self.charge_de(corps["canal"].as_str().unwrap_or(""))?;
                if c.map(|c| c["type"] != "canal.creation").unwrap_or(true) {
                    return Err("pointage : canal inconnu".into());
                }
            }
            "correction" if terrain => {
                let orig = self
                    .charge_de(corps["ref"].as_str().unwrap_or(""))?
                    .ok_or("correction : original inconnu")?;
                if orig["type"] != "pointage" {
                    return Err("correction : l'original n'est pas un pointage".into());
                }
                if orig["auteur"] != auteur && !responsable {
                    return Err("on ne corrige que ses propres pointages".into());
                }
                if corps["motif"].as_str().unwrap_or("").trim().is_empty() {
                    return Err("correction : motif requis".into());
                }
                if !corps["heure_reelle"].is_i64() && corps["annule"] != true {
                    return Err("correction : heure réelle requise (ou annulation)".into());
                }
            }
            "oubli" if terrain => {
                // Pointage oublié, déclaré après coup : un pointage complet + motif.
                if !POINTAGES.contains(&corps["evenement"].as_str().unwrap_or(""))
                    || !corps["heure_reelle"].is_i64()
                    || corps["motif"].as_str().unwrap_or("").trim().is_empty()
                {
                    return Err("oubli : evenement, heure_reelle et motif requis".into());
                }
            }
            _ => return Err(format!("type « {type_} » refusé pour cet auteur")),
        }

        let recu_le = now_ms();
        let _ = ts; // l'écart ts / recu_le est calculé côté récap, jamais bloquant
        self.db
            .execute(
                "INSERT INTO evenements (hash, auteur, seq, type, charge, sig, recu_le) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![hash, auteur, seq, type_, charge, sig, recu_le],
            )
            .map_err(|e| e.to_string())?;
        let rang = self.db.last_insert_rowid();
        self.indexer(&hash, auteur, type_, corps, genese, role_invite, recu_le)?;
        Ok(json!({ "hash": hash, "rang": rang, "recu_le": recu_le }))
    }

    /// Tient à jour les index dérivés (membres, invitations) après un ajout.
    #[allow(clippy::too_many_arguments)]
    fn indexer(
        &self,
        hash: &str,
        auteur: &str,
        type_: &str,
        corps: &Value,
        genese: bool,
        role_invite: Option<String>,
        recu_le: i64,
    ) -> Result<(), String> {
        let membre = |nom: &str, role: &str| {
            self.db.execute(
                "INSERT INTO membres (cle, nom, role, depuis) VALUES (?1, ?2, ?3, ?4)",
                params![auteur, nom.trim(), role, recu_le],
            )
        };
        let r = match type_ {
            "entreprise" if genese => {
                membre(corps["responsable"].as_str().unwrap_or(""), "responsable")
            }
            "invitation" => self.db.execute(
                "INSERT INTO invitations (code_hash, hash, role, expire) VALUES (?1, ?2, ?3, ?4)",
                params![
                    corps["code_hash"].as_str(),
                    hash,
                    corps["role"].as_str(),
                    corps["expire"].as_i64()
                ],
            ),
            "membre" => {
                let role = role_invite.unwrap_or_default();
                let code = normaliser_code(corps["code"].as_str().unwrap_or(""));
                membre(corps["nom"].as_str().unwrap_or(""), &role).and_then(|_| {
                    self.db.execute(
                        "UPDATE invitations SET utilisee_par=?1 WHERE code_hash=?2",
                        params![auteur, sha256_hex(code.as_bytes())],
                    )
                })
            }
            _ => Ok(0),
        };
        r.map(|_| ()).map_err(|e| e.to_string())
    }

    /// (rôle, expiration, utilisée par) d'une invitation, par le hash de son code.
    fn invitation(&self, code_hash: &str) -> Result<Option<(String, i64, Option<String>)>, String> {
        self.db
            .query_row(
                "SELECT role, expire, utilisee_par FROM invitations WHERE code_hash=?1",
                [code_hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// En-tête X-Pointage-Auth : "<clé>.<ts ms>.<sig de '<quoi> <ts>'>".
    pub fn authentifier(&self, entete: &str, quoi: &str) -> Result<String, String> {
        let p: Vec<&str> = entete.split('.').collect();
        let [cle, ts, sig] = p[..] else {
            return Err("en-tête mal formé".into());
        };
        let t: i64 = ts.parse().map_err(|_| "horodatage invalide")?;
        if (now_ms() - t).abs() > 10 * 60_000 {
            return Err(
                "requête trop ancienne ou horloge du téléphone décalée de plus de 10 min".into(),
            );
        }
        verifier_sig(cle, format!("{quoi} {t}").as_bytes(), sig)?;
        if cle != self.cle_publique() && self.role(cle)?.is_none() {
            return Err("pas membre".into());
        }
        Ok(cle.to_string())
    }

    pub fn lire_depuis(&self, rang: i64) -> Result<Vec<Value>, String> {
        let mut st = self
            .db
            .prepare("SELECT rang, hash, charge, sig, recu_le FROM evenements WHERE rang > ?1 ORDER BY rang")
            .map_err(|e| e.to_string())?;
        st.query_map([rang], |r| {
            Ok(
                json!({ "rang": r.get::<_, i64>(0)?, "hash": r.get::<_, String>(1)?,
                       "charge": r.get::<_, String>(2)?, "sig": r.get::<_, String>(3)?,
                       "recu_le": r.get::<_, i64>(4)? }),
            )
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())
    }

    /// Copie cohérente (VACUUM INTO) du journal et de la clé du nœud, possible à chaud.
    pub fn sauvegarder(&self, vers: &Path) -> Result<String, String> {
        let stamp = now_ms() / 1000;
        let rep = vers.join(format!("pointage-{stamp}"));
        std::fs::create_dir_all(&rep).map_err(|e| e.to_string())?;
        let cible = rep.join("journal.sqlite");
        self.db
            .execute("VACUUM INTO ?1", [cible.to_string_lossy()])
            .map_err(|e| e.to_string())?;
        std::fs::copy(self.dossier.join("noeud.cle"), rep.join("noeud.cle"))
            .map_err(|e| e.to_string())?;
        Ok(rep.to_string_lossy().into_owned())
    }

    /// Revérifie l'intégralité du journal (signatures, hash, chaînes).
    pub fn verifier_tout(&self) -> Result<usize, String> {
        let evs = self.lire_depuis(0)?;
        let mut chaines: std::collections::HashMap<String, (i64, String)> = Default::default();
        for e in &evs {
            let charge = e["charge"].as_str().unwrap();
            if sha256_hex(charge.as_bytes()) != e["hash"] {
                return Err(format!("hash faux au rang {}", e["rang"]));
            }
            let ev: Value = serde_json::from_str(charge).map_err(|x| x.to_string())?;
            let auteur = ev["auteur"].as_str().unwrap_or("").to_string();
            verifier_sig(&auteur, charge.as_bytes(), e["sig"].as_str().unwrap())
                .map_err(|x| format!("rang {} : {x}", e["rang"]))?;
            let seq = ev["seq"].as_i64().unwrap_or(-1);
            let ok = match chaines.get(&auteur) {
                None => seq == 0 && ev["prec"].is_null(),
                Some((s, h)) => seq == s + 1 && ev["prec"] == *h,
            };
            if !ok {
                return Err(format!("chaîne rompue au rang {}", e["rang"]));
            }
            chaines.insert(auteur, (seq, e["hash"].as_str().unwrap().to_string()));
        }
        Ok(evs.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal_vierge() -> (Journal, std::path::PathBuf) {
        let d =
            std::env::temp_dir().join(format!("pointage-test-{}", hex::encode(aleatoire::<6>())));
        std::fs::create_dir_all(&d).unwrap();
        (Journal::ouvrir(&d).unwrap(), d)
    }

    fn appareil() -> (SigningKey, String) {
        let k = SigningKey::from_bytes(&aleatoire::<32>());
        let pubk = hex::encode(k.verifying_key().to_bytes());
        (k, pubk)
    }

    fn entete(k: &SigningKey, cle: &str, quoi: &str, ts: i64) -> String {
        let sig = hex::encode(k.sign(format!("{quoi} {ts}").as_bytes()).to_bytes());
        format!("{cle}.{ts}.{sig}")
    }

    fn ev(
        k: &SigningKey,
        cle: &str,
        seq: i64,
        prec: Option<&str>,
        type_: &str,
        corps: Value,
    ) -> (String, String) {
        let charge = json!({"v":2,"auteur":cle,"seq":seq,"prec":prec,"ts":now_ms(),"type":type_,"corps":corps}).to_string();
        let sig = hex::encode(k.sign(charge.as_bytes()).to_bytes());
        (charge, sig)
    }

    fn h(e: &(String, String)) -> String {
        sha256_hex(e.0.as_bytes())
    }

    fn invitation(
        k: &SigningKey,
        cle: &str,
        seq: i64,
        prec: &str,
        code: &str,
        role: &str,
    ) -> (String, String) {
        let corps = json!({"code_hash": sha256_hex(code.as_bytes()), "role": role, "expire": now_ms() + 3_600_000});
        ev(k, cle, seq, Some(prec), "invitation", corps)
    }

    /// Entreprise créée sur un appareil, nœud adopté avec le code « NOEUD ».
    fn entreprise_adoptee() -> (Journal, std::path::PathBuf, SigningKey, String, String) {
        let (mut j, d) = journal_vierge();
        let (k, cle) = appareil();
        let g = ev(
            &k,
            &cle,
            0,
            None,
            "entreprise",
            json!({"nom":"Mon entreprise","responsable":"Alice"}),
        );
        let i = invitation(&k, &cle, 1, &h(&g), "NOEUD", "noeud");
        let dernier = h(&i);
        j.adopter(&[g, i], "noeud").unwrap();
        (j, d, k, cle, dernier)
    }

    #[test]
    fn noeud_vierge_refuse_une_genese_sans_son_invitation() {
        let (mut j, d) = journal_vierge();
        let (k, cle) = appareil();
        let g = ev(
            &k,
            &cle,
            0,
            None,
            "entreprise",
            json!({"nom":"E","responsable":"A"}),
        );
        assert!(j.ajouter(&g.0, &g.1).is_err(), "genèse hors adoption");
        let i = invitation(&k, &cle, 1, &h(&g), "AUTRE", "noeud");
        assert!(j.adopter(&[g.clone(), i], "NOEUD").is_err());
        let i = invitation(&k, &cle, 1, &h(&g), "NOEUD", "technicien");
        assert!(j.adopter(&[g, i], "NOEUD").is_err(), "rôle noeud exigé");
        assert!(j.entreprise().unwrap().is_none());
        assert_eq!(j.verifier_tout().unwrap(), 0, "rien d'écrit");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn adoption_puis_noeud_membre_et_createur_responsable() {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        assert_eq!(j.entreprise().unwrap().as_deref(), Some("Mon entreprise"));
        assert_eq!(j.role(&cle).unwrap().as_deref(), Some("responsable"));
        assert_eq!(j.role(&j.cle_publique()).unwrap().as_deref(), Some("noeud"));
        assert_eq!(j.verifier_tout().unwrap(), 3);
        // Une seconde genèse est refusée, même par adoption.
        let (k2, cle2) = appareil();
        let g2 = ev(
            &k2,
            &cle2,
            0,
            None,
            "entreprise",
            json!({"nom":"X","responsable":"B"}),
        );
        assert!(j.adopter(std::slice::from_ref(&g2), "NOEUD").is_err());
        assert!(j.ajouter(&g2.0, &g2.1).is_err());
        // Le nœud lit, mais ne pointe pas.
        let c = ev(
            &k,
            &cle,
            2,
            Some(&dernier),
            "canal.creation",
            json!({"client":"C"}),
        );
        j.ajouter(&c.0, &c.1).unwrap();
        let p = json!({"evenement":"depart","lieu":"atelier","canal":h(&c)});
        assert!(j.emettre("pointage", p).is_err());
        let t = now_ms();
        assert!(
            j.authentifier(&entete(&k, &cle, "GET /x", t), "GET /x")
                .is_ok()
        );
        assert_eq!(
            j.authentifier(&entete(&k2, &cle2, "GET /x", t), "GET /x")
                .unwrap_err(),
            "pas membre"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn adhesion_par_code_une_seule_fois() {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let (k2, cle2) = appareil();
        let faux = ev(
            &k2,
            &cle2,
            0,
            None,
            "membre",
            json!({"code":"FAUX","nom":"Bob"}),
        );
        assert!(j.ajouter(&faux.0, &faux.1).is_err());
        let m = ev(
            &k2,
            &cle2,
            0,
            None,
            "membre",
            json!({"code":" tech-0001 ","nom":"Bob"}),
        );
        j.ajouter(&m.0, &m.1).unwrap();
        assert_eq!(j.role(&cle2).unwrap().as_deref(), Some("technicien"));
        let (k3, cle3) = appareil();
        let m3 = ev(
            &k3,
            &cle3,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Eve"}),
        );
        assert_eq!(j.ajouter(&m3.0, &m3.1).unwrap_err(), "code déjà utilisé");
        // Un technicien n'invite pas.
        let i2 = invitation(&k2, &cle2, 1, &h(&m), "X", "responsable");
        assert!(j.ajouter(&i2.0, &i2.1).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn version_1_refusee_a_l_ajout() {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let charge = json!({"v":1,"auteur":cle,"seq":2,"prec":dernier,"ts":now_ms(),"type":"canal.creation","corps":{"client":"C"}}).to_string();
        let sig = hex::encode(k.sign(charge.as_bytes()).to_bytes());
        assert!(j.ajouter(&charge, &sig).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
}
