//! Journal signé : stockage SQLite, vérification, règles d'admission.
//!
//! Format d'un événement (la « charge ») : texte JSON signé tel quel.
//! { "v":1, "auteur":"<clé pub hex>", "seq":n, "prec":"<hash hex>"|null,
//!   "ts":<heure du téléphone, ms>, "type":"…", "corps":{…} }
//! hash = SHA-256(charge). Chaque auteur a sa propre chaîne (seq, prec).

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
             CREATE TABLE IF NOT EXISTS invitations (
               code_hash TEXT PRIMARY KEY, role TEXT NOT NULL, expire INTEGER NOT NULL, utilisee_par TEXT);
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
        let charge = json!({"v":1,"auteur":auteur,"seq":seq,"prec":prec,"ts":now_ms(),"type":type_,"corps":corps})
            .to_string();
        let sig = hex::encode(self.cle.sign(charge.as_bytes()).to_bytes());
        Ok(self.ajouter(&charge, &sig)?["hash"]
            .as_str()
            .unwrap()
            .to_string())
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

    pub fn init_entreprise(&mut self, nom: &str) -> Result<String, String> {
        if self.entreprise()?.is_some() {
            return Err("entreprise déjà initialisée sur ce nœud".into());
        }
        self.emettre("entreprise", json!({ "nom": nom }))
    }

    pub fn creer_invitation(&mut self, role: &str, heures: i64) -> Result<String, String> {
        if !["responsable", "technicien"].contains(&role) {
            return Err("rôle inconnu (responsable ou technicien)".into());
        }
        if self.entreprise()?.is_none() {
            return Err("lancer d'abord : init --entreprise \"Nom\"".into());
        }
        const ALPHA: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
        let code: String = aleatoire::<12>()
            .iter()
            .enumerate()
            .flat_map(|(i, b)| {
                let c = ALPHA[*b as usize % ALPHA.len()] as char;
                if i > 0 && i % 4 == 0 {
                    vec!['-', c]
                } else {
                    vec![c]
                }
            })
            .collect();
        self.db
            .execute(
                "INSERT INTO invitations (code_hash, role, expire) VALUES (?1, ?2, ?3)",
                params![
                    sha256_hex(code.as_bytes()),
                    role,
                    now_ms() + heures * 3_600_000
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(code)
    }

    pub fn consommer_invitation(
        &mut self,
        code: &str,
        cle: &str,
        nom: &str,
    ) -> Result<String, String> {
        if nom.is_empty() || nom.len() > 80 {
            return Err("nom invalide".into());
        }
        let h = sha256_hex(code.trim().to_uppercase().as_bytes());
        let inv: Option<(String, i64, Option<String>)> = self
            .db
            .query_row(
                "SELECT role, expire, utilisee_par FROM invitations WHERE code_hash=?1",
                [&h],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let (role, expire, utilisee) = inv.ok_or("code d'invitation inconnu")?;
        if let Some(par) = utilisee {
            // Rejouer la même adhésion (réseau coupé au mauvais moment) est sans effet.
            return if par == cle {
                Ok(role)
            } else {
                Err("code déjà utilisé".into())
            };
        }
        if expire < now_ms() {
            return Err("code expiré".into());
        }
        if self.role(cle)?.is_some() {
            return Err("cet appareil est déjà membre".into());
        }
        self.emettre("membre", json!({ "cle": cle, "nom": nom, "role": role }))?;
        self.db
            .execute(
                "UPDATE invitations SET utilisee_par=?1 WHERE code_hash=?2",
                params![cle, h],
            )
            .map_err(|e| e.to_string())?;
        Ok(role)
    }

    fn role(&self, cle: &str) -> Result<Option<String>, String> {
        self.db
            .query_row("SELECT role FROM membres WHERE cle=?1", [cle], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())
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
        if ev["v"] != 1 {
            return Err("version de format inconnue".into());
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

        let est_noeud = auteur == self.cle_publique();
        let role = self.role(auteur)?;
        if !est_noeud && role.is_none() {
            return Err("auteur inconnu de ce nœud".into());
        }
        let responsable = role.as_deref() == Some("responsable");

        match type_ {
            "entreprise" | "membre" if est_noeud => {}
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
            "pointage" if role.is_some() => {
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
            "correction" if role.is_some() => {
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
            "oubli" if role.is_some() => {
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
        if type_ == "membre" {
            self.db
                .execute(
                    "INSERT INTO membres (cle, nom, role, depuis) VALUES (?1, ?2, ?3, ?4)",
                    params![
                        corps["cle"].as_str(),
                        corps["nom"].as_str(),
                        corps["role"].as_str(),
                        recu_le
                    ],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(json!({ "hash": hash, "rang": rang, "recu_le": recu_le }))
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
