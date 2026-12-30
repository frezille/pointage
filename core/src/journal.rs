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

pub(crate) fn aleatoire<const N: usize>() -> [u8; N] {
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
/// Lieux d'une journée saisie à la main : « atelier » s'affiche « Dépôt ».
const LIEUX_JOURNEE: [&str; 3] = ["atelier", "domicile", "autre"];

/// Types dont ce code connaît les règles (étage 2). Tout autre type est admis
/// sur les seules règles communes (étage 1), s'il vient d'un membre de terrain.
/// Les types qui donnent ou retirent des droits (entreprise, invitation, invitation.annulation, membre,
/// membre.role, membre.exclusion, boite.cle) sont ici :
/// ils ne peuvent jamais passer pour un type inconnu.
const TYPES_CONNUS: [&str; 20] = [
    "entreprise",
    "invitation",
    "invitation.annulation",
    "membre",
    "membre.role",
    "membre.exclusion",
    "boite.cle",
    "canal.creation",
    "canal.cloture",
    "canal.reouverture",
    "canal.equipement",
    "canal.modification",
    "formulaire.reponse",
    "pointage",
    "correction",
    "oubli",
    "pointage.journee",
    "pointage.brouillon",
    "message.texte",
    "message.photo",
];

/// Taille maximale d'une photo jointe à un message, en octets.
pub const PHOTO_TAILLE_MAX: i64 = 5 * 1024 * 1024;

/// Vrai pour un SHA-256 en hexadécimal minuscule (64 caractères) : seul format
/// accepté pour nommer un fichier, ce qui exclut toute traversée de chemin.
pub fn hash_valide(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// Ce que l'étage 1 sait de l'auteur, passé à l'étage 2.
struct Admission<'a> {
    hash: &'a str,
    auteur: &'a str,
    seq: i64,
    genese: bool,
    adhesion: bool,
    responsable: bool,
    terrain: bool,
}

pub struct Journal {
    db: Connection,
    cle: SigningKey,
    dossier: std::path::PathBuf,
    /// Vrai seulement pendant `adopter` : la seule fenêtre où une genèse est admise.
    adoption: bool,
    /// Sur un appareil qui rejoint : hash de la genèse attendue (le `e` de
    /// l'invitation, ADR 0005). C'est la seule genèse qu'il admettra.
    entreprise_attendue: Option<String>,
}

mod appareil;
mod exclusion;
mod maillons;
mod rotation;

pub use appareil::Reception;
pub use exclusion::RETIRE;
use rotation::admettre_boite_cle;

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

/// Comme texte_valide, mais la limite compte des caractères, pas des octets.
fn texte_valide_car(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.chars().count() <= max)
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
             PRAGMA busy_timeout=5000;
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
             -- Invitations annulées (ADR 0008), dérivé des événements « invitation.annulation ».
             CREATE TABLE IF NOT EXISTS invitations_annulees (code_hash TEXT PRIMARY KEY);
             -- Membres retirés (ADR 0013), dérivé des événements « membre.exclusion » : rôle tenu
             -- avant le retrait, et dernier numéro de sa chaîne encore admis. Ajout seul.
             CREATE TABLE IF NOT EXISTS exclus (
               cle TEXT PRIMARY KEY, seq_max INTEGER NOT NULL, role_avant TEXT NOT NULL,
               le INTEGER NOT NULL, par TEXT NOT NULL);
             CREATE TRIGGER IF NOT EXISTS exclus_pas_de_modif BEFORE UPDATE ON exclus
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS exclus_pas_de_suppr BEFORE DELETE ON exclus
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             -- Le journal est en ajout seul : toute modification ou suppression est refusée.
             CREATE TRIGGER IF NOT EXISTS pas_de_modif BEFORE UPDATE ON evenements
               BEGIN SELECT RAISE(ABORT, 'journal en ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS pas_de_suppr BEFORE DELETE ON evenements
               BEGIN SELECT RAISE(ABORT, 'journal en ajout seul'); END;
             -- Sur un appareil : événements propres que le nœud a confirmés (ADR 0005).
             CREATE TABLE IF NOT EXISTS confirmes (hash TEXT PRIMARY KEY);
             -- Boîte aux lettres (ADR 0006) : clé de l'entreprise par époque, et
             -- événements déjà déposés. Ajout seul. Jamais dans le journal d'événements.
             CREATE TABLE IF NOT EXISTS cles (epoque INTEGER PRIMARY KEY, cle BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS deposes (hash TEXT PRIMARY KEY);
             -- Rotation de la clé (ADR 0014) : clés d'une époque déjà prise par une autre
             -- (rotations concurrentes), gardées pour ouvrir. Ajout seul.
             CREATE TABLE IF NOT EXISTS cles_concurrentes (cle BLOB PRIMARY KEY, epoque INTEGER NOT NULL);
             CREATE TRIGGER IF NOT EXISTS concurrentes_pas_de_modif BEFORE UPDATE ON cles_concurrentes
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS concurrentes_pas_de_suppr BEFORE DELETE ON cles_concurrentes
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             -- Enveloppes qu'aucune clé connue n'ouvre encore (époque pas encore reçue).
             -- Simple tampon : une enveloppe ouverte en sort, le journal reste la référence.
             CREATE TABLE IF NOT EXISTS illisibles (hash TEXT PRIMARY KEY, octets BLOB NOT NULL);
             -- Messages d'un chantier clôturé reçus sans contenu (ADR 0012), à leur rang
             -- réservé. Ajout seul : un maillon est comblé quand son hash est au journal.
             CREATE TABLE IF NOT EXISTS maillons (
               hash TEXT PRIMARY KEY, rang INTEGER NOT NULL UNIQUE, auteur TEXT NOT NULL,
               seq INTEGER NOT NULL, prec TEXT, type TEXT NOT NULL, canal TEXT NOT NULL);
             CREATE TRIGGER IF NOT EXISTS maillons_pas_de_modif BEFORE UPDATE ON maillons
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS maillons_pas_de_suppr BEFORE DELETE ON maillons
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             -- Enveloppes ouvertes mais pas encore admissibles (prédécesseur ou canal
             -- manquant). Ajout seul : « en attente » = ce qui n'est pas encore au journal.
             CREATE TABLE IF NOT EXISTS en_attente (
               hash TEXT PRIMARY KEY, charge TEXT NOT NULL, sig TEXT NOT NULL);
             CREATE TRIGGER IF NOT EXISTS attente_pas_de_modif BEFORE UPDATE ON en_attente
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS attente_pas_de_suppr BEFORE DELETE ON en_attente
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS cles_pas_de_modif BEFORE UPDATE ON cles
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS cles_pas_de_suppr BEFORE DELETE ON cles
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS deposes_pas_de_modif BEFORE UPDATE ON deposes
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS deposes_pas_de_suppr BEFORE DELETE ON deposes
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            db,
            cle: SigningKey::from_bytes(&graine),
            dossier: dossier.to_path_buf(),
            adoption: false,
            entreprise_attendue: None,
        })
    }

    pub fn cle_publique(&self) -> String {
        hex::encode(self.cle.verifying_key().to_bytes())
    }

    fn dernier(&self, auteur: &str) -> Result<Option<(i64, String)>, String> {
        self.db
            .query_row(
                // Un maillon vide compte dans la chaîne (ADR 0012).
                "SELECT seq, hash FROM evenements WHERE auteur=?1
                 UNION ALL SELECT seq, hash FROM maillons WHERE auteur=?1
                 ORDER BY seq DESC LIMIT 1",
                [auteur],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Signe et ajoute un événement à la chaîne de ce pair (nœud ou appareil).
    pub fn emettre(&mut self, type_: &str, corps: Value) -> Result<String, String> {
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
        if let Some(m) = self.maillon_vide(&hash)? {
            return self.combler(charge, sig, &m);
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

        let mut role = self.role(auteur)?;
        // Un membre retiré garde son ancien rôle pour sa chaîne jusqu'à seq_max (ADR 0013).
        if role.as_deref() == Some(RETIRE) {
            role = Some(self.role_avant_retrait(auteur, seq)?);
        }
        let genese = type_ == "entreprise" && self.entreprise()?.is_none();
        let adhesion = type_ == "membre" && role.is_none();
        if role.is_none() && !genese && !adhesion {
            return Err("auteur inconnu de ce nœud".into());
        }
        let ctx = Admission {
            hash: &hash,
            auteur,
            seq,
            genese,
            adhesion,
            responsable: role.as_deref() == Some("responsable"),
            // Un nœud est membre pour lire et relayer, jamais pour écrire dans un fil.
            terrain: matches!(role.as_deref(), Some("responsable" | "technicien")),
        };

        // Étage 1 (ADR 0003) : règles communes à tous les types.
        self.admettre_enveloppe(corps)?;
        // Étage 2 : règles du type, s'il est connu. Un type inconnu est archivé
        // et relayé tel quel ; il n'alimente aucun index, donc ne donne aucun droit.
        let role_invite = if TYPES_CONNUS.contains(&type_) {
            self.admettre_type(&ctx, type_, corps)?
        } else if ctx.terrain {
            None
        } else {
            return Err(format!("type « {type_} » : réservé aux membres de terrain"));
        };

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

    /// Étage 1 : tout événement, connu ou non. Le corps est un objet, l'aperçu
    /// (texte de repli pour un client qui ne connaît pas le type) reste court,
    /// et un canal cité existe.
    fn admettre_enveloppe(&self, corps: &Value) -> Result<(), String> {
        if !corps.is_object() {
            return Err("corps : objet JSON attendu".into());
        }
        if let Some(a) = corps.get("apercu")
            && a.as_str().map(|t| t.chars().count() > 200).unwrap_or(true)
        {
            return Err("aperçu : texte de 200 caractères au plus".into());
        }
        if corps.get("canal").is_some() && !self.canal_existe(&corps["canal"])? {
            return Err("canal inconnu".into());
        }
        Ok(())
    }

    /// Étage 2 : règles propres à un type connu. Renvoie le rôle donné par une
    /// adhésion, seul cas où un événement crée un droit.
    fn admettre_type(
        &self,
        ctx: &Admission,
        type_: &str,
        corps: &Value,
    ) -> Result<Option<String>, String> {
        match type_ {
            "entreprise" if ctx.genese => {
                let attendue = self.entreprise_attendue.as_deref() == Some(ctx.hash);
                if !self.adoption && !attendue {
                    return Err("nœud pas encore rattaché à une entreprise".into());
                }
                if ctx.seq != 0 {
                    return Err("genèse : premier événement de son auteur".into());
                }
                texte_valide(&corps["nom"], 120).ok_or("genèse : nom d'entreprise requis")?;
                texte_valide(&corps["responsable"], 80).ok_or("genèse : prénom requis")?;
            }
            "entreprise" if ctx.responsable => {
                texte_valide(&corps["nom"], 120).ok_or("entreprise : nom requis")?;
            }
            "invitation" if ctx.responsable => {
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
            "membre" if ctx.adhesion => {
                if ctx.seq != 0 {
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
                if self.invitation_annulee(&sha256_hex(code.as_bytes()))? {
                    return Err("invitation annulée".into());
                }
                if expire < now_ms() {
                    return Err("code expiré".into());
                }
                return Ok(Some(role));
            }
            "invitation.annulation" if ctx.responsable => {
                self.admettre_annulation_d_invitation(corps)?
            }
            "membre.role" if ctx.responsable => self.admettre_changement_de_role(corps)?,
            "membre.exclusion" if ctx.responsable => self.admettre_exclusion(ctx.auteur, corps)?,
            "boite.cle" if ctx.responsable => admettre_boite_cle(corps)?,
            "canal.creation" if ctx.responsable => {
                if corps["client"].as_str().unwrap_or("").trim().is_empty() {
                    return Err("canal : client requis".into());
                }
                if let Some(l) = corps.get("equipements") {
                    crate::equipements::valider(l)?;
                }
            }
            "canal.equipement" if ctx.terrain => {
                if !self.canal_existe(&corps["canal"])? {
                    return Err("équipement : canal inconnu".into());
                }
                if self.canal_clos(corps["canal"].as_str().unwrap_or(""))? {
                    return Err("équipement : chantier clôturé".into());
                }
                crate::equipements::valider(&corps["ajoute"])?;
            }
            "formulaire.reponse" if ctx.terrain => {
                if !self.canal_existe(&corps["canal"])? {
                    return Err("formulaire : canal inconnu".into());
                }
                if self.canal_clos(corps["canal"].as_str().unwrap_or(""))? {
                    return Err("formulaire : chantier clôturé".into());
                }
                crate::formulaires::valider_reponse(corps)?;
            }
            "canal.modification" if ctx.terrain => {
                if !self.canal_existe(&corps["canal"])? {
                    return Err("modification : canal inconnu".into());
                }
                if self.canal_clos(corps["canal"].as_str().unwrap_or(""))? {
                    return Err("modification : chantier clôturé".into());
                }
                crate::chantiers::valider_modification(corps, ctx.responsable)?;
            }
            "canal.cloture" | "canal.reouverture" if ctx.responsable => {
                let c = self.charge_de(corps["canal"].as_str().unwrap_or(""))?;
                if c.map(|c| c["type"] != "canal.creation").unwrap_or(true) {
                    return Err("canal inconnu".into());
                }
            }
            "pointage" if ctx.terrain => {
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
            "correction" if ctx.terrain => {
                let orig = self
                    .charge_de(corps["ref"].as_str().unwrap_or(""))?
                    .ok_or("correction : original inconnu")?;
                if orig["auteur"] != ctx.auteur && !ctx.responsable {
                    return Err("on ne corrige que ses propres pointages".into());
                }
                if corps["motif"].as_str().unwrap_or("").trim().is_empty() {
                    return Err("correction : motif requis".into());
                }
                match orig["type"].as_str().unwrap_or("") {
                    "pointage" => {
                        if !corps["heure_reelle"].is_i64() && corps["annule"] != true {
                            return Err("correction : heure réelle requise (ou annulation)".into());
                        }
                    }
                    "pointage.journee" => {
                        if corps["annule"] != true {
                            let r = corps.get("remplace").ok_or(
                                "correction : journée de remplacement requise (ou annulation)",
                            )?;
                            let auteur = orig["auteur"].as_str().unwrap_or("");
                            let ref_ = corps["ref"].as_str();
                            self.valider_journee(auteur, r, ref_)?;
                        }
                    }
                    _ => return Err("correction : l'original n'est pas un pointage".into()),
                }
            }
            "oubli" if ctx.terrain => {
                // Pointage oublié, déclaré après coup : un pointage complet + motif.
                if !POINTAGES.contains(&corps["evenement"].as_str().unwrap_or(""))
                    || !corps["heure_reelle"].is_i64()
                    || corps["motif"].as_str().unwrap_or("").trim().is_empty()
                {
                    return Err("oubli : evenement, heure_reelle et motif requis".into());
                }
            }
            "pointage.journee" if ctx.terrain => {
                self.valider_journee(ctx.auteur, corps, None)?;
                if let Some(b) = corps.get("brouillon") {
                    self.brouillon_ouvert(ctx.auteur, b)?;
                }
            }
            "pointage.brouillon" if ctx.terrain => self.admettre_brouillon(ctx.auteur, corps)?,
            "message.texte" if ctx.terrain => {
                if !self.canal_existe(&corps["canal"])? {
                    return Err("message : canal inconnu".into());
                }
                if self.canal_clos(corps["canal"].as_str().unwrap_or(""))? {
                    return Err("message : chantier clôturé".into());
                }
                texte_valide_car(&corps["texte"], 2000)
                    .ok_or("message : texte requis, 2000 caractères au plus")?;
            }
            "message.photo" if ctx.terrain => {
                if !self.canal_existe(&corps["canal"])? {
                    return Err("photo : canal inconnu".into());
                }
                if self.canal_clos(corps["canal"].as_str().unwrap_or(""))? {
                    return Err("photo : chantier clôturé".into());
                }
                let fichier = corps["fichier"].as_str().unwrap_or("");
                if !hash_valide(fichier) {
                    return Err("photo : fichier = SHA-256 en hexadécimal minuscule".into());
                }
                match corps["taille"].as_i64() {
                    Some(t) if (1..=PHOTO_TAILLE_MAX).contains(&t) => {}
                    _ => return Err("photo : taille de 1 octet à 5 Mo requise".into()),
                }
                if !corps["legende"].is_null() {
                    texte_valide_car(&corps["legende"], 500)
                        .ok_or("photo : légende de 500 caractères au plus")?;
                }
            }
            _ => return Err(format!("type « {type_} » refusé pour cet auteur")),
        }
        Ok(None)
    }

    /// ADR 0008 : annule une invitation existante, ni utilisée ni déjà annulée.
    fn admettre_annulation_d_invitation(&self, corps: &Value) -> Result<(), String> {
        let h = corps["code_hash"].as_str().unwrap_or("");
        let (_, _, utilisee) = self
            .invitation(h)?
            .ok_or("annulation : invitation inconnue")?;
        if utilisee.is_some() {
            return Err("annulation : invitation déjà utilisée".into());
        }
        if self.invitation_annulee(h)? {
            return Err("annulation : invitation déjà annulée".into());
        }
        Ok(())
    }

    fn invitation_annulee(&self, code_hash: &str) -> Result<bool, String> {
        self.db
            .query_row(
                "SELECT COUNT(*) FROM invitations_annulees WHERE code_hash=?1",
                [code_hash],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .map_err(|e| e.to_string())
    }

    /// ADR 0007 : le rôle d'un membre existant passe de technicien à responsable
    /// ou l'inverse. Le dernier responsable reste responsable.
    fn admettre_changement_de_role(&self, corps: &Value) -> Result<(), String> {
        let nouveau = corps["role"].as_str().unwrap_or("");
        if !matches!(nouveau, "technicien" | "responsable") {
            return Err("rôle : technicien ou responsable attendu".into());
        }
        let actuel = self
            .role(corps["membre"].as_str().unwrap_or(""))?
            .ok_or("rôle : membre inconnu")?;
        if actuel == "noeud" {
            return Err("rôle : le nœud n'a pas de rôle à changer".into());
        }
        if actuel == RETIRE {
            return Err("rôle : membre retiré".into());
        }
        if actuel == nouveau {
            return Err(format!("rôle : déjà {nouveau}"));
        }
        let responsables: i64 = self
            .db
            .query_row(
                "SELECT COUNT(*) FROM membres WHERE role='responsable'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if actuel == "responsable" && responsables <= 1 {
            return Err("rôle : il faut au moins un responsable".into());
        }
        Ok(())
    }

    /// Un chantier est clos si sa dernière clôture/réouverture est une clôture.
    fn canal_clos(&self, canal: &str) -> Result<bool, String> {
        let mut req = self
            .db
            .prepare(
                "SELECT type, charge FROM evenements
                 WHERE type IN ('canal.cloture','canal.reouverture') ORDER BY rang DESC",
            )
            .map_err(|e| e.to_string())?;
        let lignes = req
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for l in lignes {
            let (type_, charge) = l.map_err(|e| e.to_string())?;
            let c: Value = serde_json::from_str(&charge).unwrap_or(Value::Null);
            if c["corps"]["canal"] == canal {
                return Ok(type_ == "canal.cloture");
            }
        }
        Ok(false)
    }

    fn canal_existe(&self, canal: &Value) -> Result<bool, String> {
        let c = self.charge_de(canal.as_str().unwrap_or(""))?;
        Ok(c.map(|c| c["type"] == "canal.creation").unwrap_or(false))
    }

    /// Une journée de pointage saisie à la main (ADR 0003). `exclure` : la
    /// journée qu'une correction remplace, ignorée dans le contrôle de doublon.
    fn valider_journee(
        &self,
        auteur: &str,
        corps: &Value,
        exclure: Option<&str>,
    ) -> Result<(), String> {
        if !self.canal_existe(&corps["canal"])? {
            return Err("journée : canal inconnu".into());
        }
        valider_horaires(corps)?;
        let jour = corps["jour"].as_str().unwrap_or("");
        if self.journee_existe(auteur, jour, corps["canal"].as_str().unwrap_or(""), exclure)? {
            return Err("journée déjà saisie pour ce chantier : corrige la première".into());
        }
        Ok(())
    }

    /// Pointage brouillon (ADR 0018) : une journée sans chantier, rattachée plus
    /// tard par une `pointage.journee` qui la cite. `remplace` (hash du brouillon
    /// d'origine) le modifie, ou l'annule avec `annule: true`.
    fn admettre_brouillon(&self, auteur: &str, corps: &Value) -> Result<(), String> {
        if corps.get("canal").is_some() {
            return Err("brouillon : sans chantier".into());
        }
        if let Some(r) = corps.get("remplace") {
            self.brouillon_ouvert(auteur, r)?;
            if corps["annule"] == true {
                return Ok(());
            }
        }
        valider_horaires(corps)
    }

    /// Le brouillon d'origine `h`, du même auteur, ni annulé ni déjà rattaché.
    fn brouillon_ouvert(&self, auteur: &str, h: &Value) -> Result<(), String> {
        let h = h.as_str().unwrap_or("");
        let orig = self
            .charge_de(h)?
            .filter(|o| o["type"] == "pointage.brouillon" && o["corps"].get("remplace").is_none())
            .ok_or("brouillon inconnu")?;
        if orig["auteur"] != auteur {
            return Err("on ne touche qu'à ses propres brouillons".into());
        }
        let ferme: i64 = self
            .db
            .query_row(
                "SELECT COUNT(*) FROM evenements WHERE
                   (type='pointage.brouillon' AND json_extract(charge,'$.corps.remplace')=?1
                     AND json_extract(charge,'$.corps.annule')=1)
                   OR (type='pointage.journee' AND json_extract(charge,'$.corps.brouillon')=?1)",
                [h],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if ferme > 0 {
            return Err("brouillon déjà rattaché ou supprimé".into());
        }
        Ok(())
    }
}

/// Jour, horaires, lieux et durées d'une journée ou d'un brouillon.
fn valider_horaires(corps: &Value) -> Result<(), String> {
    let jour = corps["jour"].as_str().unwrap_or("");
    let b = jour.as_bytes();
    let format_ok = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !format_ok {
        return Err("journée : jour au format AAAA-MM-JJ".into());
    }
    let borne = |cle: &str| -> Result<(i64, &str), String> {
        let heure = corps[cle]["heure"]
            .as_i64()
            .ok_or(format!("journée : heure de {cle} requise"))?;
        let lieu = corps[cle]["lieu"].as_str().unwrap_or("");
        if !LIEUX_JOURNEE.contains(&lieu) {
            return Err(format!(
                "journée : lieu de {cle} (atelier, domicile, autre)"
            ));
        }
        Ok((heure, lieu))
    };
    let (depart, _) = borne("depart")?;
    let (retour, _) = borne("retour")?;
    let duree = |cle: &str| -> Result<i64, String> {
        corps[cle]
            .as_i64()
            .filter(|m| (0..=1440).contains(m))
            .ok_or(format!("journée : {cle} entre 0 et 1440"))
    };
    let hors_site = duree("trajet_aller_min")? + duree("trajet_retour_min")? + duree("pause_min")?;
    let amplitude = (retour - depart) / 60_000;
    if amplitude <= 0 || amplitude > 1440 {
        return Err("journée : le retour suit le départ, dans les 24 h".into());
    }
    if hors_site >= amplitude {
        return Err("journée : trajets et pause dépassent l'amplitude".into());
    }
    if let Some(n) = corps.get("note")
        && n.as_str().map(|t| t.chars().count() > 500).unwrap_or(true)
    {
        return Err("journée : note de 500 caractères au plus".into());
    }
    Ok(())
}

impl Journal {
    /// Une journée non annulée du même auteur, même jour, même chantier.
    fn journee_existe(
        &self,
        auteur: &str,
        jour: &str,
        canal: &str,
        exclure: Option<&str>,
    ) -> Result<bool, String> {
        self.db
            .query_row(
                "SELECT COUNT(*) FROM evenements e
                 WHERE e.type='pointage.journee' AND e.auteur=?1
                   AND json_extract(e.charge,'$.corps.jour')=?2
                   AND json_extract(e.charge,'$.corps.canal')=?3
                   AND e.hash IS NOT ?4
                   AND NOT EXISTS (SELECT 1 FROM evenements c WHERE c.type='correction'
                       AND json_extract(c.charge,'$.corps.ref')=e.hash
                       AND json_extract(c.charge,'$.corps.annule')=1)",
                params![auteur, jour, canal, exclure],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .map_err(|e| e.to_string())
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
            "invitation.annulation" => self.db.execute(
                "INSERT INTO invitations_annulees (code_hash) VALUES (?1)",
                params![corps["code_hash"].as_str()],
            ),
            // Le rôle effectif d'un membre est celui de son dernier changement admis.
            "membre.exclusion" => self.indexer_exclusion(auteur, corps, recu_le),
            "boite.cle" => self.indexer_boite_cle(corps).map(|_| 0),
            "membre.role" => self.db.execute(
                "UPDATE membres SET role=?1 WHERE cle=?2",
                params![corps["role"].as_str(), corps["membre"].as_str()],
            ),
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
        if cle != self.cle_publique() {
            match self.role(cle)?.as_deref() {
                None => return Err("pas membre".into()),
                Some(RETIRE) => return Err("membre retiré de l'équipe".into()),
                Some(_) => {}
            }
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

    /// Fichiers cités par les photos du journal (SHA-256), sans doublon. Sert à savoir
    /// lesquels réclamer aux autres pairs (ADR 0011).
    pub fn fichiers_cites(&self) -> Result<Vec<String>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT DISTINCT json_extract(charge, '$.corps.fichier') FROM evenements
                 WHERE type = 'message.photo' ORDER BY rang",
            )
            .map_err(|e| e.to_string())?;
        let cites: Vec<Option<String>> = st
            .query_map([], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        Ok(cites
            .into_iter()
            .flatten()
            .filter(|f| hash_valide(f))
            .collect())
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
    /// Derniers rangs du journal et des maillons : change à chaque ajout. Permet
    /// de ne revérifier le journal que s'il a bougé.
    pub fn derniers_rangs(&self) -> Result<(i64, i64), String> {
        self.db
            .query_row(
                "SELECT COALESCE((SELECT MAX(rang) FROM evenements), 0),
                        COALESCE((SELECT MAX(rang) FROM maillons), 0)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())
    }

    pub fn verifier_tout(&self) -> Result<usize, String> {
        let evs = self.lire_depuis(0)?;
        let vides = self.maillons_vides()?;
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
            // Un maillon vide (ADR 0012) prolonge la chaîne : son hash est fixé par le prec suivant.
            while let Some((s, h)) = chaines.get(&auteur).cloned() {
                match vides.get(&(auteur.clone(), s + 1)) {
                    Some((hm, pm)) if *pm == Value::String(h) => {
                        chaines.insert(auteur.clone(), (s + 1, hm.clone()));
                    }
                    _ => break,
                }
            }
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
pub(crate) mod tests {
    use super::*;

    pub(crate) fn journal_vierge() -> (Journal, std::path::PathBuf) {
        let d =
            std::env::temp_dir().join(format!("pointage-test-{}", hex::encode(aleatoire::<6>())));
        std::fs::create_dir_all(&d).unwrap();
        (Journal::ouvrir(&d).unwrap(), d)
    }

    pub(crate) fn appareil() -> (SigningKey, String) {
        let k = SigningKey::from_bytes(&aleatoire::<32>());
        let pubk = hex::encode(k.verifying_key().to_bytes());
        (k, pubk)
    }

    fn entete(k: &SigningKey, cle: &str, quoi: &str, ts: i64) -> String {
        let sig = hex::encode(k.sign(format!("{quoi} {ts}").as_bytes()).to_bytes());
        format!("{cle}.{ts}.{sig}")
    }

    pub(crate) fn ev(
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

    pub(crate) fn h(e: &(String, String)) -> String {
        sha256_hex(e.0.as_bytes())
    }

    pub(crate) fn invitation(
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
    pub(crate) fn entreprise_adoptee() -> (Journal, std::path::PathBuf, SigningKey, String, String)
    {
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

    /// Responsable (seq suivant 3), technicien inscrit (seq suivant 1) : clés et chaînes.
    #[allow(clippy::type_complexity)]
    pub(crate) fn equipe_de_deux() -> (
        Journal,
        std::path::PathBuf,
        (SigningKey, String, String),
        (SigningKey, String, String),
    ) {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let (k2, cle2) = appareil();
        let m = ev(
            &k2,
            &cle2,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Bob"}),
        );
        j.ajouter(&m.0, &m.1).unwrap();
        (j, d, (k, cle, h(&i)), (k2, cle2, h(&m)))
    }

    #[test]
    fn annulation_d_invitation() {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let ch = sha256_hex(b"TECH-0001");
        let annuler = |j: &mut Journal, seq: i64, prec: &str, ch: &str| {
            let e = ev(
                &k,
                &cle,
                seq,
                Some(prec),
                "invitation.annulation",
                json!({"code_hash": ch, "apercu": "Invitation annulée"}),
            );
            j.ajouter(&e.0, &e.1).map(|_| h(&e))
        };
        // Code inconnu refusé.
        let inconnu = sha256_hex(b"AUTRE");
        assert!(annuler(&mut j, 3, &h(&i), &inconnu).is_err());
        let a = annuler(&mut j, 3, &h(&i), &ch).unwrap();
        // Double annulation refusée.
        assert!(annuler(&mut j, 4, &a, &ch).is_err());
        // L'adhésion avec le code annulé est refusée.
        let (k2, cle2) = appareil();
        let m = ev(
            &k2,
            &cle2,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Bob"}),
        );
        assert_eq!(j.ajouter(&m.0, &m.1).unwrap_err(), "invitation annulée");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn annulation_refusee_au_technicien_et_si_deja_utilisee() {
        let (mut j, d, resp, tech) = equipe_de_deux();
        let (k2, cle2, prec2) = &tech;
        let ch = sha256_hex(b"TECH-0001");
        let e = ev(
            k2,
            cle2,
            1,
            Some(prec2),
            "invitation.annulation",
            json!({"code_hash": ch}),
        );
        assert!(j.ajouter(&e.0, &e.1).is_err());
        let (k, cle, prec) = &resp;
        let e = ev(
            k,
            cle,
            3,
            Some(prec),
            "invitation.annulation",
            json!({"code_hash": ch}),
        );
        assert_eq!(
            j.ajouter(&e.0, &e.1).unwrap_err(),
            "annulation : invitation déjà utilisée"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    fn changer_role(
        j: &mut Journal,
        (k, cle, prec): &(SigningKey, String, String),
        seq: i64,
        cible: &str,
        role: &str,
    ) -> Result<String, String> {
        let corps = json!({"membre": cible, "role": role, "apercu": "x"});
        let e = ev(k, cle, seq, Some(prec), "membre.role", corps);
        j.ajouter(&e.0, &e.1).map(|_| h(&e))
    }

    fn creation(
        j: &mut Journal,
        (k, cle, prec): &(SigningKey, String, String),
        seq: i64,
    ) -> Result<Value, String> {
        let e = ev(
            k,
            cle,
            seq,
            Some(prec),
            "canal.creation",
            json!({"client": "C"}),
        );
        j.ajouter(&e.0, &e.1)
    }

    #[test]
    fn promotion_puis_retrogradation_changent_les_droits() {
        let (mut j, d, resp, tech) = equipe_de_deux();
        assert!(creation(&mut j, &tech, 1).is_err());
        let h1 = changer_role(&mut j, &resp, 3, &tech.1, "responsable").unwrap();
        assert_eq!(j.role(&tech.1).unwrap().as_deref(), Some("responsable"));
        creation(&mut j, &tech, 1).unwrap();
        let resp = (resp.0, resp.1, h1);
        changer_role(&mut j, &resp, 4, &tech.1, "technicien").unwrap();
        assert_eq!(j.role(&tech.1).unwrap().as_deref(), Some("technicien"));
        let apres = (tech.0, tech.1, String::new());
        let dernier = j.dernier(&apres.1).unwrap().unwrap().1;
        assert!(creation(&mut j, &(apres.0, apres.1, dernier), 2).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn changement_de_role_refuse_dans_les_cas_interdits() {
        let (mut j, d, resp, tech) = equipe_de_deux();
        // Un technicien n'émet pas de changement de rôle.
        assert!(changer_role(&mut j, &tech, 1, &resp.1, "technicien").is_err());
        // Dernier responsable non rétrogradable.
        assert!(changer_role(&mut j, &resp, 3, &resp.1, "technicien").is_err());
        // Rôle identique, rôle inconnu, clé inconnue, nœud.
        assert!(changer_role(&mut j, &resp, 3, &tech.1, "technicien").is_err());
        assert!(changer_role(&mut j, &resp, 3, &tech.1, "chef").is_err());
        assert!(changer_role(&mut j, &resp, 3, &appareil().1, "responsable").is_err());
        let noeud = j
            .membres()
            .unwrap()
            .into_iter()
            .find(|m| m.2 == "noeud")
            .unwrap()
            .0;
        assert!(changer_role(&mut j, &resp, 3, &noeud, "responsable").is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn date_d_adhesion_dans_la_liste_des_membres() {
        let (j, d, _, tech) = equipe_de_deux();
        let m = j
            .membres()
            .unwrap()
            .into_iter()
            .find(|m| m.0 == tech.1)
            .unwrap();
        assert!(m.3 > 0);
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
    /// Entreprise adoptée, un technicien inscrit et un chantier créé.
    /// Renvoie (journal, dossier, clé tech, pub tech, dernier hash tech, canal).
    fn chantier_ouvert() -> (
        Journal,
        std::path::PathBuf,
        SigningKey,
        String,
        String,
        String,
    ) {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let c = ev(
            &k,
            &cle,
            3,
            Some(&h(&i)),
            "canal.creation",
            json!({"client":"C"}),
        );
        j.ajouter(&c.0, &c.1).unwrap();
        let (kt, ct) = appareil();
        let m = ev(
            &kt,
            &ct,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Bob"}),
        );
        j.ajouter(&m.0, &m.1).unwrap();
        (j, d, kt, ct, h(&m), h(&c))
    }

    const H7: i64 = 1_797_000_000_000;

    fn journee(
        canal: &str,
        jour: &str,
        dep: i64,
        ret: i64,
        aller: i64,
        retour: i64,
        pause: i64,
    ) -> Value {
        json!({"canal":canal,"apercu":"Pointage","jour":jour,
               "depart":{"heure":dep,"lieu":"atelier"},"retour":{"heure":ret,"lieu":"domicile"},
               "trajet_aller_min":aller,"trajet_retour_min":retour,"pause_min":pause})
    }

    #[test]
    fn type_inconnu_archive_d_un_technicien_refuse_du_noeud() {
        let (mut j, d, kt, ct, prec, canal) = chantier_ouvert();
        let x = ev(
            &kt,
            &ct,
            1,
            Some(&prec),
            "piece.consommee",
            json!({"canal":canal,"apercu":"Joint 35 mm","ref_piece":"J35"}),
        );
        j.ajouter(&x.0, &x.1).unwrap();
        assert!(
            j.emettre("piece.consommee", json!({"apercu":"x"})).is_err(),
            "le nœud n'écrit pas"
        );
        // Étage 1 toujours appliqué : canal inexistant, corps non objet, aperçu trop long.
        let y = ev(
            &kt,
            &ct,
            2,
            Some(&h(&x)),
            "piece.consommee",
            json!({"canal":"0".repeat(64)}),
        );
        assert_eq!(j.ajouter(&y.0, &y.1).unwrap_err(), "canal inconnu");
        let y = ev(&kt, &ct, 2, Some(&h(&x)), "note", json!("texte"));
        assert!(j.ajouter(&y.0, &y.1).is_err());
        let y = ev(
            &kt,
            &ct,
            2,
            Some(&h(&x)),
            "note",
            json!({"apercu":"a".repeat(201)}),
        );
        assert!(j.ajouter(&y.0, &y.1).is_err());
        assert_eq!(j.verifier_tout().unwrap(), 7);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn type_d_administration_jamais_traite_comme_inconnu() {
        let (mut j, d, kt, ct, prec, _) = chantier_ouvert();
        let i = invitation(&kt, &ct, 1, &prec, "X", "responsable");
        assert!(j.ajouter(&i.0, &i.1).is_err(), "un technicien n'invite pas");
        let e = ev(
            &kt,
            &ct,
            1,
            Some(&prec),
            "entreprise",
            json!({"nom":"Pirate"}),
        );
        assert!(
            j.ajouter(&e.0, &e.1).is_err(),
            "un technicien ne renomme pas"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn message_texte_admission() {
        let (mut j, d, kt, ct, prec, canal) = chantier_ouvert();
        let m = |seq: i64, prec: &str, corps: Value| {
            ev(&kt, &ct, seq, Some(prec), "message.texte", corps)
        };
        let a = m(
            1,
            &prec,
            json!({"canal":canal,"texte":"Bonjour","apercu":"Bonjour"}),
        );
        j.ajouter(&a.0, &a.1).unwrap();
        let b = m(2, &h(&a), json!({"canal":canal,"texte":"  "}));
        assert!(j.ajouter(&b.0, &b.1).is_err(), "texte vide");
        let b = m(2, &h(&a), json!({"canal":canal,"texte":"x".repeat(2001)}));
        assert!(j.ajouter(&b.0, &b.1).is_err(), "texte trop long");
        let b = m(2, &h(&a), json!({"texte":"sans canal"}));
        assert!(j.ajouter(&b.0, &b.1).is_err(), "canal requis");
        assert!(
            j.emettre("message.texte", json!({"canal":canal,"texte":"Salut"}))
                .is_err(),
            "le nœud n'écrit pas"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn message_photo_admission() {
        let (mut j, d, kt, ct, prec, canal) = chantier_ouvert();
        let hash = "a".repeat(64);
        let p = |seq: i64, prec: &str, corps: Value| {
            ev(&kt, &ct, seq, Some(prec), "message.photo", corps)
        };
        let a = p(
            1,
            &prec,
            json!({"canal":canal,"fichier":hash,"taille":120000,"legende":"Moteur","apercu":"Photo"}),
        );
        j.ajouter(&a.0, &a.1).unwrap();
        let b = p(
            2,
            &h(&a),
            json!({"canal":canal,"fichier":"A".repeat(64),"taille":10}),
        );
        assert!(j.ajouter(&b.0, &b.1).is_err(), "hash en majuscules");
        let b = p(
            2,
            &h(&a),
            json!({"canal":canal,"fichier":"../x","taille":10}),
        );
        assert!(j.ajouter(&b.0, &b.1).is_err(), "hash invalide");
        let b = p(
            2,
            &h(&a),
            json!({"canal":canal,"fichier":hash,"taille":5 * 1024 * 1024 + 1}),
        );
        assert!(j.ajouter(&b.0, &b.1).is_err(), "trop gros");
        let b = p(2, &h(&a), json!({"canal":canal,"fichier":hash,"taille":0}));
        assert!(j.ajouter(&b.0, &b.1).is_err(), "vide");
        assert_eq!(
            j.fichiers_cites().unwrap(),
            vec![hash.clone()],
            "fichiers cités"
        );
        let b = p(
            2,
            &h(&a),
            json!({"canal":canal,"fichier":hash,"taille":9,"legende":"x".repeat(501)}),
        );
        assert!(j.ajouter(&b.0, &b.1).is_err(), "légende trop longue");
        assert!(
            j.emettre(
                "message.photo",
                json!({"canal":canal,"fichier":hash,"taille":9})
            )
            .is_err(),
            "le nœud n'écrit pas"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn equipements_et_modification_admis_refuses_si_clos() {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let mauvais = ev(
            &k,
            &cle,
            3,
            Some(&h(&i)),
            "canal.creation",
            json!({"client":"C","equipements":["P2","p2"]}),
        );
        assert!(
            j.ajouter(&mauvais.0, &mauvais.1)
                .unwrap_err()
                .contains("double")
        );
        let c = ev(
            &k,
            &cle,
            3,
            Some(&h(&i)),
            "canal.creation",
            json!({"client":"C","equipement":"P2","equipements":["P2"]}),
        );
        j.ajouter(&c.0, &c.1).unwrap();
        let (kt, ct) = appareil();
        let m = ev(
            &kt,
            &ct,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Bob"}),
        );
        j.ajouter(&m.0, &m.1).unwrap();
        let canal = h(&c);
        let vide = ev(
            &kt,
            &ct,
            1,
            Some(&h(&m)),
            "canal.equipement",
            json!({"canal":canal,"ajoute":[]}),
        );
        assert!(j.ajouter(&vide.0, &vide.1).is_err());
        let a = ev(
            &kt,
            &ct,
            1,
            Some(&h(&m)),
            "canal.equipement",
            json!({"canal":canal,"ajoute":["Armoire"],"apercu":"Équipement ajouté : Armoire"}),
        );
        j.ajouter(&a.0, &a.1).unwrap();
        let mc = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "canal.modification",
            json!({"canal":canal,"client":"D"}),
        );
        assert!(j.ajouter(&mc.0, &mc.1).unwrap_err().contains("responsable"));
        let mm = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "canal.modification",
            json!({"canal":canal,"motif":"Maintenance"}),
        );
        j.ajouter(&mm.0, &mm.1).unwrap();
        let r = ev(
            &k,
            &cle,
            4,
            Some(&h(&c)),
            "canal.modification",
            json!({"canal":canal,"client":"D"}),
        );
        j.ajouter(&r.0, &r.1).unwrap();
        let x = ev(
            &k,
            &cle,
            5,
            Some(&h(&r)),
            "canal.cloture",
            json!({"canal":canal}),
        );
        j.ajouter(&x.0, &x.1).unwrap();
        let b = ev(
            &kt,
            &ct,
            3,
            Some(&h(&mm)),
            "canal.equipement",
            json!({"canal":canal,"ajoute":["Pompe"]}),
        );
        assert!(j.ajouter(&b.0, &b.1).unwrap_err().contains("clôturé"));
        let bm = ev(
            &kt,
            &ct,
            3,
            Some(&h(&mm)),
            "canal.modification",
            json!({"canal":canal,"motif":"X"}),
        );
        assert!(j.ajouter(&bm.0, &bm.1).unwrap_err().contains("clôturé"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn message_photo_refuse_sur_chantier_clos() {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let c = ev(
            &k,
            &cle,
            3,
            Some(&h(&i)),
            "canal.creation",
            json!({"client":"C"}),
        );
        j.ajouter(&c.0, &c.1).unwrap();
        let (kt, ct) = appareil();
        let m = ev(
            &kt,
            &ct,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Bob"}),
        );
        j.ajouter(&m.0, &m.1).unwrap();
        let canal = h(&c);
        let x = ev(
            &k,
            &cle,
            4,
            Some(&h(&c)),
            "canal.cloture",
            json!({"canal":canal}),
        );
        j.ajouter(&x.0, &x.1).unwrap();
        let t = ev(
            &kt,
            &ct,
            1,
            Some(&h(&m)),
            "message.photo",
            json!({"canal":canal,"fichier":"b".repeat(64),"taille":10}),
        );
        assert!(j.ajouter(&t.0, &t.1).unwrap_err().contains("clôturé"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn formulaire_reponse_admis_puis_refuse_si_clos_ou_invalide() {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let c = ev(
            &k,
            &cle,
            3,
            Some(&h(&i)),
            "canal.creation",
            json!({"client":"C"}),
        );
        j.ajouter(&c.0, &c.1).unwrap();
        let (kt, ct) = appareil();
        let m = ev(
            &kt,
            &ct,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Bob"}),
        );
        j.ajouter(&m.0, &m.1).unwrap();
        let canal = h(&c);
        let v = json!({"type":"Dépannage","remise_en_route":"À revoir"});
        let bon = crate::formulaires::corps_reponse(&canal, "rapport-intervention", Some("P3"), &v)
            .unwrap();
        let mauvais = json!({"canal":canal,"modele":"rapport-intervention","version":1,"valeurs":{"type":"Autre"}});
        let r = ev(&kt, &ct, 1, Some(&h(&m)), "formulaire.reponse", mauvais);
        assert!(j.ajouter(&r.0, &r.1).is_err());
        let r = ev(&kt, &ct, 1, Some(&h(&m)), "formulaire.reponse", bon.clone());
        j.ajouter(&r.0, &r.1).unwrap();
        let x = ev(
            &k,
            &cle,
            4,
            Some(&h(&c)),
            "canal.cloture",
            json!({"canal":canal}),
        );
        j.ajouter(&x.0, &x.1).unwrap();
        let r2 = ev(&kt, &ct, 2, Some(&h(&r)), "formulaire.reponse", bon);
        assert!(j.ajouter(&r2.0, &r2.1).unwrap_err().contains("clôturé"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn message_texte_refuse_sur_chantier_clos() {
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let c = ev(
            &k,
            &cle,
            3,
            Some(&h(&i)),
            "canal.creation",
            json!({"client":"C"}),
        );
        j.ajouter(&c.0, &c.1).unwrap();
        let (kt, ct) = appareil();
        let m = ev(
            &kt,
            &ct,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Bob"}),
        );
        j.ajouter(&m.0, &m.1).unwrap();
        let canal = h(&c);
        let x = ev(
            &k,
            &cle,
            4,
            Some(&h(&c)),
            "canal.cloture",
            json!({"canal":canal}),
        );
        j.ajouter(&x.0, &x.1).unwrap();
        let t = ev(
            &kt,
            &ct,
            1,
            Some(&h(&m)),
            "message.texte",
            json!({"canal":canal,"texte":"Salut"}),
        );
        assert!(j.ajouter(&t.0, &t.1).unwrap_err().contains("clôturé"));
        let r = ev(
            &k,
            &cle,
            5,
            Some(&h(&x)),
            "canal.reouverture",
            json!({"canal":canal}),
        );
        j.ajouter(&r.0, &r.1).unwrap();
        j.ajouter(&t.0, &t.1).unwrap();
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn journee_valide_doublon_et_amplitude() {
        let (mut j, d, kt, ct, prec, canal) = chantier_ouvert();
        // 7h30 → 17h15 : 585 min d'amplitude, 140 min hors site.
        let dep = H7;
        let ret = H7 + 585 * 60_000;
        let a = ev(
            &kt,
            &ct,
            1,
            Some(&prec),
            "pointage.journee",
            journee(&canal, "2026-12-10", dep, ret, 45, 50, 45),
        );
        j.ajouter(&a.0, &a.1).unwrap();
        let b = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "pointage.journee",
            journee(&canal, "2026-12-10", dep, ret, 0, 0, 0),
        );
        assert!(
            j.ajouter(&b.0, &b.1)
                .unwrap_err()
                .contains("corrige la première")
        );
        let b = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "pointage.journee",
            journee(&canal, "2026-12-11", dep, ret, 300, 200, 85),
        );
        assert!(j.ajouter(&b.0, &b.1).unwrap_err().contains("amplitude"));
        let b = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "pointage.journee",
            journee(&canal, "2026-12-11", ret, dep, 0, 0, 0),
        );
        assert!(j.ajouter(&b.0, &b.1).is_err(), "retour avant départ");
        let b = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "pointage.journee",
            journee(&canal, "11/12/2026", dep, ret, 0, 0, 0),
        );
        assert!(j.ajouter(&b.0, &b.1).is_err(), "format du jour");
        let mut c = journee(&canal, "2026-12-11", dep, ret, 0, 0, 0);
        c["depart"]["lieu"] = json!("lune");
        let b = ev(&kt, &ct, 2, Some(&h(&a)), "pointage.journee", c);
        assert!(j.ajouter(&b.0, &b.1).is_err(), "lieu inconnu");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn brouillon_modifie_puis_rattache_une_seule_fois() {
        let (mut j, d, kt, ct, prec, canal) = chantier_ouvert();
        let ret = H7 + 585 * 60_000;
        let mut corps = journee(&canal, "2026-12-16", H7, ret, 30, 30, 45);
        corps.as_object_mut().unwrap().remove("canal");
        corps["note"] = json!("Compresseur, client à confirmer");
        let avec_canal = ev(
            &kt,
            &ct,
            1,
            Some(&prec),
            "pointage.brouillon",
            journee(&canal, "2026-12-16", H7, ret, 0, 0, 0),
        );
        assert!(
            j.ajouter(&avec_canal.0, &avec_canal.1)
                .unwrap_err()
                .contains("sans chantier")
        );
        let mut trop = corps.clone();
        trop["pause_min"] = json!(600);
        let x = ev(&kt, &ct, 1, Some(&prec), "pointage.brouillon", trop);
        assert!(j.ajouter(&x.0, &x.1).unwrap_err().contains("amplitude"));
        let b = ev(
            &kt,
            &ct,
            1,
            Some(&prec),
            "pointage.brouillon",
            corps.clone(),
        );
        j.ajouter(&b.0, &b.1).unwrap();

        // Modification : cite le brouillon d'origine, jamais une modification.
        let mut modif = corps.clone();
        modif["remplace"] = json!(h(&b));
        modif["pause_min"] = json!(30);
        let m = ev(&kt, &ct, 2, Some(&h(&b)), "pointage.brouillon", modif);
        j.ajouter(&m.0, &m.1).unwrap();
        let mut faux = corps.clone();
        faux["remplace"] = json!(h(&m));
        let x = ev(&kt, &ct, 3, Some(&h(&m)), "pointage.brouillon", faux);
        assert!(
            j.ajouter(&x.0, &x.1)
                .unwrap_err()
                .contains("brouillon inconnu")
        );

        // Rattachement : une vraie journée qui cite le brouillon, une seule fois.
        let mut jr = journee(&canal, "2026-12-16", H7, ret, 30, 30, 30);
        jr["brouillon"] = json!(h(&b));
        let r = ev(&kt, &ct, 3, Some(&h(&m)), "pointage.journee", jr.clone());
        j.ajouter(&r.0, &r.1).unwrap();
        jr["jour"] = json!("2026-12-17");
        let x = ev(&kt, &ct, 4, Some(&h(&r)), "pointage.journee", jr);
        assert!(j.ajouter(&x.0, &x.1).unwrap_err().contains("déjà rattaché"));
        let x = ev(
            &kt,
            &ct,
            4,
            Some(&h(&r)),
            "pointage.brouillon",
            json!({"remplace":h(&b),"annule":true}),
        );
        assert!(j.ajouter(&x.0, &x.1).unwrap_err().contains("déjà rattaché"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn brouillon_d_un_autre_intouchable_et_annulation() {
        // Comme chantier_ouvert, en gardant la clé du responsable.
        let (mut j, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        j.ajouter(&i.0, &i.1).unwrap();
        let c = ev(
            &k,
            &cle,
            3,
            Some(&h(&i)),
            "canal.creation",
            json!({"client":"C"}),
        );
        j.ajouter(&c.0, &c.1).unwrap();
        let canal = h(&c);
        let (kt, ct) = appareil();
        let m = ev(
            &kt,
            &ct,
            0,
            None,
            "membre",
            json!({"code":"TECH-0001","nom":"Bob"}),
        );
        j.ajouter(&m.0, &m.1).unwrap();
        let prec = h(&m);
        let ret = H7 + 585 * 60_000;
        let mut corps = journee(&canal, "2026-12-16", H7, ret, 30, 30, 45);
        corps.as_object_mut().unwrap().remove("canal");
        let b = ev(&kt, &ct, 1, Some(&prec), "pointage.brouillon", corps);
        j.ajouter(&b.0, &b.1).unwrap();
        let x = ev(
            &k,
            &cle,
            4,
            Some(&canal),
            "pointage.brouillon",
            json!({"remplace":h(&b),"annule":true}),
        );
        assert!(
            j.ajouter(&x.0, &x.1)
                .unwrap_err()
                .contains("propres brouillons")
        );
        let a = ev(
            &kt,
            &ct,
            2,
            Some(&h(&b)),
            "pointage.brouillon",
            json!({"remplace":h(&b),"annule":true}),
        );
        j.ajouter(&a.0, &a.1).unwrap();
        let mut jr = journee(&canal, "2026-12-16", H7, ret, 30, 30, 30);
        jr["brouillon"] = json!(h(&b));
        let x = ev(&kt, &ct, 3, Some(&h(&a)), "pointage.journee", jr);
        assert!(j.ajouter(&x.0, &x.1).unwrap_err().contains("supprimé"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn journee_corrigee_puis_annulee_libere_le_jour() {
        let (mut j, d, kt, ct, prec, canal) = chantier_ouvert();
        let ret = H7 + 585 * 60_000;
        let a = ev(
            &kt,
            &ct,
            1,
            Some(&prec),
            "pointage.journee",
            journee(&canal, "2026-12-10", H7, ret, 45, 50, 45),
        );
        j.ajouter(&a.0, &a.1).unwrap();
        let sans_motif = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "correction",
            json!({"ref":h(&a),"remplace":journee(&canal, "2026-12-10", H7, ret, 30, 30, 45)}),
        );
        assert!(j.ajouter(&sans_motif.0, &sans_motif.1).is_err());
        let fausse = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "correction",
            json!({"ref":h(&a),"motif":"m","remplace":journee(&canal, "2026-12-10", H7, ret, 600, 0, 0)}),
        );
        assert!(
            j.ajouter(&fausse.0, &fausse.1).is_err(),
            "remplacement revalidé"
        );
        let c = ev(
            &kt,
            &ct,
            2,
            Some(&h(&a)),
            "correction",
            json!({"ref":h(&a),"motif":"trajet surestimé","remplace":journee(&canal, "2026-12-10", H7, ret, 30, 30, 45)}),
        );
        j.ajouter(&c.0, &c.1).unwrap();
        let x = ev(
            &kt,
            &ct,
            3,
            Some(&h(&c)),
            "correction",
            json!({"ref":h(&a),"motif":"doublon","annule":true}),
        );
        j.ajouter(&x.0, &x.1).unwrap();
        let n = ev(
            &kt,
            &ct,
            4,
            Some(&h(&x)),
            "pointage.journee",
            journee(&canal, "2026-12-10", H7, ret, 0, 0, 0),
        );
        j.ajouter(&n.0, &n.1).unwrap();
        std::fs::remove_dir_all(d).unwrap();
    }
}
