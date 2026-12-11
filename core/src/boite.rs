//! Boîte aux lettres chiffrée (ADR 0006) : enveloppes, identifiant et jeton.
//!
//! Un événement signé sort du téléphone dans une enveloppe chiffrée par la clé
//! de l'entreprise. Format binaire :
//!   version (1 octet, = 1) | époque (4 octets, grand-boutiste) | nonce (24) | chiffré
//! Le clair est le JSON {"charge":…, "sig":…} de l'événement. Les données
//! associées (AAD) sont l'identifiant de boîte : une enveloppe ne s'ouvre
//! que dans la boîte pour laquelle elle a été scellée.

use crate::journal::aleatoire;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Mutex;

pub const VERSION_ENVELOPPE: u8 = 1;
/// Taille maximale d'une enveloppe acceptée par la boîte, en octets.
pub const ENVELOPPE_MAX: usize = 6 * 1024 * 1024;
const ENTETE: usize = 1 + 4 + 24;
/// Taille maximale d'un fichier chiffré : photo maximale + marge d'enveloppe.
pub const FICHIER_MAX: usize = crate::journal::PHOTO_TAILLE_MAX as usize + 1024;

/// Identifiant public de la boîte, dérivé de la clé : hex(SHA-256("pointage-boite-v1" || clé)).
pub fn id_boite(cle: &[u8]) -> String {
    derive(b"pointage-boite-v1", cle)
}

/// Jeton de dépôt et de lecture : hex(SHA-256("pointage-jeton-v1" || clé)).
/// La boîte n'en garde que le SHA-256.
pub fn jeton_boite(cle: &[u8]) -> String {
    derive(b"pointage-jeton-v1", cle)
}

fn derive(etiquette: &[u8], cle: &[u8]) -> String {
    hex::encode(
        Sha256::new()
            .chain_update(etiquette)
            .chain_update(cle)
            .finalize(),
    )
}

/// Octets en hexadécimal minuscule : l'encodage des enveloppes dans l'API de lecture.
pub fn en_hex(octets: &[u8]) -> String {
    hex::encode(octets)
}

/// Vrai pour un identifiant de boîte bien formé : 64 caractères hexadécimaux minuscules.
pub fn id_valide(id: &str) -> bool {
    crate::journal::hash_valide(id)
}

fn chiffre(cle: &[u8]) -> Result<XChaCha20Poly1305, String> {
    XChaCha20Poly1305::new_from_slice(cle).map_err(|_| "clé d'entreprise invalide".to_string())
}

/// Chiffre des octets pour la boîte de `cle`, avec des données associées.
fn sceller_octets(cle: &[u8], epoque: u32, aad: &[u8], clair: &[u8]) -> Result<Vec<u8>, String> {
    let nonce = aleatoire::<24>();
    let chiffre = chiffre(cle)?
        .encrypt(&XNonce::from(nonce), Payload { msg: clair, aad })
        .map_err(|_| "chiffrement impossible".to_string())?;
    let mut sortie = Vec::with_capacity(ENTETE + chiffre.len());
    sortie.push(VERSION_ENVELOPPE);
    sortie.extend_from_slice(&epoque.to_be_bytes());
    sortie.extend_from_slice(&nonce);
    sortie.extend_from_slice(&chiffre);
    Ok(sortie)
}

fn ouvrir_octets(cle: &[u8], aad: &[u8], enveloppe: &[u8]) -> Result<Vec<u8>, String> {
    if enveloppe.len() <= ENTETE || enveloppe[0] != VERSION_ENVELOPPE {
        return Err("enveloppe inconnue".into());
    }
    let nonce: [u8; 24] = enveloppe[5..ENTETE]
        .try_into()
        .map_err(|_| "enveloppe mal formée")?;
    chiffre(cle)?
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &enveloppe[ENTETE..],
                aad,
            },
        )
        .map_err(|_| "enveloppe illisible".to_string())
}

/// Chiffre un événement (charge + signature) pour la boîte de `cle`.
pub fn sceller(cle: &[u8], epoque: u32, charge: &str, sig: &str) -> Result<Vec<u8>, String> {
    let clair = json!({ "charge": charge, "sig": sig }).to_string();
    sceller_octets(cle, epoque, id_boite(cle).as_bytes(), clair.as_bytes())
}

/// Ouvre une enveloppe : renvoie (charge, signature). Ne vérifie PAS la
/// signature : c'est l'admission du journal qui s'en charge.
pub fn ouvrir(cle: &[u8], enveloppe: &[u8]) -> Result<(String, String), String> {
    let clair = ouvrir_octets(cle, id_boite(cle).as_bytes(), enveloppe)?;
    let v: Value = serde_json::from_slice(&clair).map_err(|_| "enveloppe mal formée")?;
    match (v["charge"].as_str(), v["sig"].as_str()) {
        (Some(c), Some(s)) => Ok((c.to_string(), s.to_string())),
        _ => Err("enveloppe mal formée".into()),
    }
}

/// Nom d'un fichier dans la boîte : hex(SHA-256("pointage-fichier-v1" || clé
/// || hash_clair)). Sans la clé, le serveur ne peut pas le relier à l'empreinte
/// en clair du fichier.
pub fn nom_fichier(cle: &[u8], hash_clair: &str) -> String {
    hex::encode(
        Sha256::new()
            .chain_update(b"pointage-fichier-v1")
            .chain_update(cle)
            .chain_update(hash_clair.as_bytes())
            .finalize(),
    )
}

/// Chiffre un fichier (déjà adressé par le SHA-256 de son clair) pour la boîte.
pub fn sceller_fichier(
    cle: &[u8],
    epoque: u32,
    id_boite: &str,
    hash_clair: &str,
    octets: &[u8],
) -> Result<Vec<u8>, String> {
    let aad = [id_boite.as_bytes(), hash_clair.as_bytes()].concat();
    sceller_octets(cle, epoque, &aad, octets)
}

/// Ouvre l'enveloppe d'un fichier et vérifie que le clair a bien l'empreinte attendue.
pub fn ouvrir_fichier(
    cle: &[u8],
    id_boite: &str,
    hash_clair: &str,
    enveloppe: &[u8],
) -> Result<Vec<u8>, String> {
    let aad = [id_boite.as_bytes(), hash_clair.as_bytes()].concat();
    let clair = ouvrir_octets(cle, &aad, enveloppe)?;
    if hex::encode(Sha256::digest(&clair)) != hash_clair {
        return Err("fichier altéré".into());
    }
    Ok(clair)
}

/// Époque de la clé qui a scellé l'enveloppe (0 pour la première).
pub fn epoque(enveloppe: &[u8]) -> Option<u32> {
    let b: [u8; 4] = enveloppe.get(1..5)?.try_into().ok()?;
    Some(u32::from_be_bytes(b))
}

// ---------- Côté serveur : la boîte aux lettres ----------

/// Au plus 500 enveloppes (et environ 8 Mo) par réponse de lecture.
pub const LECTURE_MAX: usize = 500;
const LECTURE_OCTETS_MAX: usize = 8 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum ErreurBoite {
    IdInvalide,
    JetonRefuse,
    EnveloppeInvalide,
    /// Le plafond de stockage du serveur est atteint.
    Pleine,
    /// Abonnement aux réveils mal formé ou vers une destination refusée.
    AbonnementInvalide,
    /// Trop d'abonnements actifs pour cette boîte.
    TropDAbonnements,
    Interne,
}

impl ErreurBoite {
    /// Message sobre, sans détail interne (section 6 de CLAUDE.md).
    pub fn message(&self) -> &'static str {
        match self {
            Self::IdInvalide => "identifiant de boîte invalide",
            Self::JetonRefuse => "jeton refusé",
            Self::EnveloppeInvalide => "enveloppe invalide",
            Self::Pleine => "boîte aux lettres pleine",
            Self::AbonnementInvalide => "abonnement invalide",
            Self::TropDAbonnements => "trop d'abonnements",
            Self::Interne => "erreur interne",
        }
    }
}

impl From<rusqlite::Error> for ErreurBoite {
    fn from(_: rusqlite::Error) -> Self {
        Self::Interne
    }
}

/// Un abonnement aux réveils (UnifiedPush) : où poster, et les clés publiques
/// du téléphone pour chiffrer le message (RFC 8291), en base64url.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Abonnement {
    pub rang: i64,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

/// Nombre maximal d'abonnements actifs par boîte.
pub const ABONNEMENTS_MAX: usize = 50;

/// Stockage des boîtes : SQLite en ajout seul. Le serveur ne garde que le
/// SHA-256 du jeton de chaque boîte, et des octets qu'il ne peut pas lire.
pub struct Boite {
    db: Mutex<Connection>,
    /// Taille maximale de la base, en octets : sans quota par boîte, c'est ce
    /// qui empêche un serveur public de remplir le disque.
    plafond: u64,
}

/// Plafond par défaut de la base des boîtes : 1 Gio.
pub const PLAFOND_DEFAUT: u64 = 1024 * 1024 * 1024;

/// Comparaison en temps constant de deux SHA-256 (hex ou octets de même longueur).
fn egaux(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl Boite {
    pub fn ouvrir(chemin: &Path) -> Result<Self, String> {
        let db = Connection::open(chemin).map_err(|e| e.to_string())?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA busy_timeout=5000;
             CREATE TABLE IF NOT EXISTS boites (id TEXT PRIMARY KEY, jeton_hash TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS enveloppes (
               rang INTEGER PRIMARY KEY AUTOINCREMENT, boite TEXT NOT NULL,
               recu_le INTEGER NOT NULL, donnees BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS fichiers (
               boite TEXT NOT NULL, nom TEXT NOT NULL, donnees BLOB NOT NULL,
               PRIMARY KEY (boite, nom));
             CREATE TRIGGER IF NOT EXISTS fichiers_pas_de_modif BEFORE UPDATE ON fichiers
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS fichiers_pas_de_suppr BEFORE DELETE ON fichiers
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE INDEX IF NOT EXISTS enveloppes_boite ON enveloppes (boite, rang);
             CREATE TRIGGER IF NOT EXISTS boites_pas_de_modif BEFORE UPDATE ON boites
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS boites_pas_de_suppr BEFORE DELETE ON boites
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS enveloppes_pas_de_modif BEFORE UPDATE ON enveloppes
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS enveloppes_pas_de_suppr BEFORE DELETE ON enveloppes
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TABLE IF NOT EXISTS abonnements (
               rang INTEGER PRIMARY KEY AUTOINCREMENT, boite TEXT NOT NULL,
               endpoint TEXT NOT NULL, p256dh TEXT NOT NULL, auth TEXT NOT NULL,
               cree_le INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS abonnements_retires (
               rang INTEGER PRIMARY KEY AUTOINCREMENT, abonnement INTEGER NOT NULL,
               retire_le INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS abonnements_boite ON abonnements (boite, endpoint);
             CREATE TRIGGER IF NOT EXISTS abonnements_pas_de_modif BEFORE UPDATE ON abonnements
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS abonnements_pas_de_suppr BEFORE DELETE ON abonnements
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS retires_pas_de_modif BEFORE UPDATE ON abonnements_retires
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS retires_pas_de_suppr BEFORE DELETE ON abonnements_retires
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            db: Mutex::new(db),
            plafond: PLAFOND_DEFAUT,
        })
    }

    pub fn avec_plafond(mut self, octets: u64) -> Self {
        self.plafond = octets;
        self
    }

    /// Taille occupée par la base (pages utilisées), en octets.
    fn taille(db: &Connection) -> Result<u64, ErreurBoite> {
        let pages: i64 = db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let libres: i64 = db.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
        let page: i64 = db.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        Ok(((pages - libres).max(0) * page) as u64)
    }

    /// Vérifie le jeton d'une boîte. Si `fixer`, le premier dépôt fixe le jeton.
    /// Renvoie Ok(false) quand la boîte n'existe pas (lecture seulement).
    fn controler(db: &Connection, id: &str, jeton: &str, fixer: bool) -> Result<bool, ErreurBoite> {
        if !id_valide(id) {
            return Err(ErreurBoite::IdInvalide);
        }
        if !id_valide(jeton) {
            return Err(ErreurBoite::JetonRefuse);
        }
        let hash = hex::encode(Sha256::digest(jeton.as_bytes()));
        if fixer {
            db.execute(
                "INSERT OR IGNORE INTO boites (id, jeton_hash) VALUES (?1, ?2)",
                params![id, hash],
            )?;
        }
        let connu: Option<String> = db
            .query_row("SELECT jeton_hash FROM boites WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        match connu {
            None => Ok(false),
            Some(h) if egaux(h.as_bytes(), hash.as_bytes()) => Ok(true),
            Some(_) => Err(ErreurBoite::JetonRefuse),
        }
    }

    /// Dépose une enveloppe ; renvoie son rang. Le premier dépôt fixe le jeton.
    pub fn deposer(&self, id: &str, jeton: &str, octets: &[u8]) -> Result<i64, ErreurBoite> {
        if octets.len() <= ENTETE || octets.len() > ENVELOPPE_MAX || octets[0] != VERSION_ENVELOPPE
        {
            return Err(ErreurBoite::EnveloppeInvalide);
        }
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if Self::taille(&db)? + octets.len() as u64 > self.plafond {
            return Err(ErreurBoite::Pleine);
        }
        db.execute_batch("BEGIN IMMEDIATE")?;
        let r = (|| {
            Self::controler(&db, id, jeton, true)?;
            db.execute(
                "INSERT INTO enveloppes (boite, recu_le, donnees) VALUES (?1, ?2, ?3)",
                params![id, crate::journal::now_ms(), octets],
            )?;
            Ok(db.last_insert_rowid())
        })();
        db.execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        r
    }

    /// Dépose un fichier chiffré ; idempotent (un nom déjà présent n'est pas
    /// réécrit ni recompté). Compte dans le plafond comme une enveloppe.
    pub fn deposer_fichier(
        &self,
        id: &str,
        jeton: &str,
        nom: &str,
        octets: &[u8],
    ) -> Result<(), ErreurBoite> {
        if !id_valide(nom) {
            return Err(ErreurBoite::EnveloppeInvalide);
        }
        if octets.len() <= ENTETE || octets.len() > FICHIER_MAX || octets[0] != VERSION_ENVELOPPE {
            return Err(ErreurBoite::EnveloppeInvalide);
        }
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db.execute_batch("BEGIN IMMEDIATE")?;
        let r = (|| {
            Self::controler(&db, id, jeton, true)?;
            let present: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM fichiers WHERE boite=?1 AND nom=?2)",
                params![id, nom],
                |r| r.get(0),
            )?;
            if present {
                return Ok(());
            }
            if Self::taille(&db)? + octets.len() as u64 > self.plafond {
                return Err(ErreurBoite::Pleine);
            }
            db.execute(
                "INSERT INTO fichiers (boite, nom, donnees) VALUES (?1, ?2, ?3)",
                params![id, nom, octets],
            )?;
            Ok(())
        })();
        db.execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        r
    }

    /// Fichier chiffré de la boîte, ou None s'il n'est pas (encore) déposé.
    pub fn lire_fichier(
        &self,
        id: &str,
        jeton: &str,
        nom: &str,
    ) -> Result<Option<Vec<u8>>, ErreurBoite> {
        if !id_valide(nom) {
            return Err(ErreurBoite::EnveloppeInvalide);
        }
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if !Self::controler(&db, id, jeton, false)? {
            return Ok(None);
        }
        Ok(db
            .query_row(
                "SELECT donnees FROM fichiers WHERE boite=?1 AND nom=?2",
                params![id, nom],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Abonnements actifs : le plus récent de chaque endpoint, s'il n'a pas été retiré.
    fn actifs(db: &Connection, id: &str) -> Result<Vec<Abonnement>, ErreurBoite> {
        let mut st = db.prepare(
            "SELECT a.rang, a.endpoint, a.p256dh, a.auth FROM abonnements a
             WHERE a.boite=?1
               AND a.rang = (SELECT MAX(rang) FROM abonnements WHERE boite=a.boite AND endpoint=a.endpoint)
               AND NOT EXISTS (SELECT 1 FROM abonnements_retires r WHERE r.abonnement=a.rang)
             ORDER BY a.rang",
        )?;
        let lignes = st.query_map([id], |r| {
            Ok(Abonnement {
                rang: r.get(0)?,
                endpoint: r.get(1)?,
                p256dh: r.get(2)?,
                auth: r.get(3)?,
            })
        })?;
        Ok(lignes.collect::<Result<_, _>>()?)
    }

    /// Enregistre un abonnement (la validation de la destination est faite par
    /// l'appelant). Même endpoint = nouvelle ligne : la plus récente fait foi.
    /// Rien n'est écrit si l'abonnement actif est déjà identique.
    pub fn abonner(&self, id: &str, jeton: &str, a: &Abonnement) -> Result<(), ErreurBoite> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db.execute_batch("BEGIN IMMEDIATE")?;
        let r = (|| {
            Self::controler(&db, id, jeton, true)?;
            let actifs = Self::actifs(&db, id)?;
            let identique = |x: &Abonnement| {
                x.endpoint == a.endpoint && x.p256dh == a.p256dh && x.auth == a.auth
            };
            if actifs.iter().any(identique) {
                return Ok(());
            }
            let autres = actifs.iter().filter(|x| x.endpoint != a.endpoint).count();
            if autres >= ABONNEMENTS_MAX {
                return Err(ErreurBoite::TropDAbonnements);
            }
            db.execute(
                "INSERT INTO abonnements (boite, endpoint, p256dh, auth, cree_le) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, a.endpoint, a.p256dh, a.auth, crate::journal::now_ms()],
            )?;
            Ok(())
        })();
        db.execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        r
    }

    /// Abonnements actifs d'une boîte (usage interne : réveils après dépôt).
    pub fn abonnements_actifs(&self, id: &str) -> Result<Vec<Abonnement>, ErreurBoite> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        Self::actifs(&db, id)
    }

    /// Marque un abonnement retiré (le push a répondu 404 ou 410) : ligne d'ajout.
    pub fn retirer_abonnement(&self, rang: i64) -> Result<(), ErreurBoite> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db.execute(
            "INSERT INTO abonnements_retires (abonnement, retire_le) VALUES (?1, ?2)",
            params![rang, crate::journal::now_ms()],
        )?;
        Ok(())
    }

    /// Dernier rang de la boîte (0 si vide ou inconnue), après contrôle du jeton.
    pub fn dernier_rang(&self, id: &str, jeton: &str) -> Result<i64, ErreurBoite> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if !Self::controler(&db, id, jeton, false)? {
            return Ok(0);
        }
        let r: Option<i64> = db.query_row(
            "SELECT MAX(rang) FROM enveloppes WHERE boite=?1",
            [id],
            |r| r.get(0),
        )?;
        Ok(r.unwrap_or(0))
    }

    /// Enveloppes de la boîte au-delà du rang `depuis`, avec leur rang.
    /// Une boîte inconnue est vide : un identifiant ne se devine pas.
    pub fn lire(
        &self,
        id: &str,
        jeton: &str,
        depuis: i64,
    ) -> Result<Vec<(i64, Vec<u8>)>, ErreurBoite> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if !Self::controler(&db, id, jeton, false)? {
            return Ok(vec![]);
        }
        let mut st = db.prepare(
            "SELECT rang, donnees FROM enveloppes WHERE boite=?1 AND rang>?2 ORDER BY rang LIMIT ?3",
        )?;
        let lignes = st.query_map(params![id, depuis, LECTURE_MAX as i64], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?;
        let mut sortie = vec![];
        let mut total = 0;
        for l in lignes {
            let (rang, octets) = l?;
            total += octets.len();
            if !sortie.is_empty() && total > LECTURE_OCTETS_MAX {
                break;
            }
            sortie.push((rang, octets));
        }
        Ok(sortie)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cle(n: u8) -> Vec<u8> {
        vec![n; 32]
    }

    #[test]
    fn aller_retour() {
        let e = sceller(&cle(1), 0, "{\"a\":1}", "abcd").unwrap();
        assert_eq!(e[0], 1);
        assert_eq!(epoque(&e), Some(0));
        assert_eq!(
            ouvrir(&cle(1), &e).unwrap(),
            ("{\"a\":1}".to_string(), "abcd".to_string())
        );
        // Nonce aléatoire : deux scellés du même clair diffèrent.
        assert_ne!(e, sceller(&cle(1), 0, "{\"a\":1}", "abcd").unwrap());
    }

    #[test]
    fn fichier_aller_retour_et_refus() {
        let c = cle(1);
        let clair = b"octets de photo".to_vec();
        let h = hex::encode(Sha256::digest(&clair));
        let id = id_boite(&c);
        let e = sceller_fichier(&c, 0, &id, &h, &clair).unwrap();
        assert_eq!(ouvrir_fichier(&c, &id, &h, &e).unwrap(), clair);
        assert_ne!(nom_fichier(&c, &h), h);
        assert_ne!(nom_fichier(&c, &h), nom_fichier(&cle(2), &h));
        assert!(
            ouvrir_fichier(&cle(2), &id, &h, &e).is_err(),
            "mauvaise clé"
        );
        let mut alt = e.clone();
        let n = alt.len();
        alt[n - 1] ^= 1;
        assert!(ouvrir_fichier(&c, &id, &h, &alt).is_err(), "altération");
        let autre = hex::encode(Sha256::digest(b"autre"));
        assert!(ouvrir_fichier(&c, &id, &autre, &e).is_err(), "mauvais hash");
        // Scellé sous un hash qui n'est pas celui du clair : refusé à l'ouverture.
        let faux = sceller_fichier(&c, 0, &id, &autre, &clair).unwrap();
        assert!(ouvrir_fichier(&c, &id, &autre, &faux).is_err());
    }

    #[test]
    fn mauvaise_cle_refusee() {
        let e = sceller(&cle(1), 0, "x", "y").unwrap();
        assert!(ouvrir(&cle(2), &e).is_err());
    }

    #[test]
    fn enveloppe_alteree_refusee() {
        let mut e = sceller(&cle(1), 0, "x", "y").unwrap();
        let n = e.len();
        e[n - 1] ^= 1;
        assert!(ouvrir(&cle(1), &e).is_err());
        assert!(ouvrir(&cle(1), &e[..10]).is_err());
        let mut v = sceller(&cle(1), 0, "x", "y").unwrap();
        v[0] = 9;
        assert!(ouvrir(&cle(1), &v).is_err(), "version inconnue");
    }

    #[test]
    fn aad_d_une_autre_boite_refusee() {
        // Même clé de chiffrement, mais scellée pour une autre boîte : on
        // reproduit ce cas en chiffrant avec une AAD étrangère.
        let c = cle(1);
        let nonce = [7u8; 24];
        let clair = json!({"charge":"x","sig":"y"}).to_string();
        let chiffre = chiffre(&c)
            .unwrap()
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: clair.as_bytes(),
                    aad: id_boite(&cle(2)).as_bytes(),
                },
            )
            .unwrap();
        let mut e = vec![1, 0, 0, 0, 0];
        e.extend_from_slice(&nonce);
        e.extend_from_slice(&chiffre);
        assert!(ouvrir(&c, &e).is_err());
    }

    #[test]
    fn id_et_jeton_distincts_et_bien_formes() {
        let (i, j) = (id_boite(&cle(1)), jeton_boite(&cle(1)));
        assert!(id_valide(&i) && id_valide(&j));
        assert_ne!(i, j);
        assert_ne!(i, id_boite(&cle(2)));
    }

    fn boite_temp() -> (Boite, std::path::PathBuf) {
        let d =
            std::env::temp_dir().join(format!("pointage-boite-{}", hex::encode(aleatoire::<6>())));
        std::fs::create_dir_all(&d).unwrap();
        (Boite::ouvrir(&d.join("boite.sqlite")).unwrap(), d)
    }

    #[test]
    fn depot_et_lecture_depuis_un_rang() {
        let (b, d) = boite_temp();
        let (id, jeton) = (id_boite(&cle(1)), jeton_boite(&cle(1)));
        assert_eq!(
            b.lire(&id, &jeton, 0).unwrap(),
            vec![],
            "boîte inconnue : vide"
        );
        let e1 = sceller(&cle(1), 0, "a", "b").unwrap();
        let e2 = sceller(&cle(1), 0, "c", "d").unwrap();
        let r1 = b.deposer(&id, &jeton, &e1).unwrap();
        let r2 = b.deposer(&id, &jeton, &e2).unwrap();
        assert!(r2 > r1);
        assert_eq!(
            b.lire(&id, &jeton, 0).unwrap(),
            vec![(r1, e1), (r2, e2.clone())]
        );
        assert_eq!(b.lire(&id, &jeton, r1).unwrap(), vec![(r2, e2)]);
        assert!(b.lire(&id, &jeton, r2).unwrap().is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn mauvais_jeton_id_invalide_et_enveloppe_invalide_refuses() {
        let (b, d) = boite_temp();
        let (id, jeton) = (id_boite(&cle(1)), jeton_boite(&cle(1)));
        let e = sceller(&cle(1), 0, "a", "b").unwrap();
        b.deposer(&id, &jeton, &e).unwrap();
        let autre = jeton_boite(&cle(2));
        assert_eq!(b.deposer(&id, &autre, &e), Err(ErreurBoite::JetonRefuse));
        assert_eq!(b.lire(&id, &autre, 0), Err(ErreurBoite::JetonRefuse));
        assert_eq!(b.lire(&id, "xyz", 0), Err(ErreurBoite::JetonRefuse));
        assert_eq!(
            b.deposer("../etc", &jeton, &e),
            Err(ErreurBoite::IdInvalide)
        );
        assert_eq!(
            b.lire(&id.to_uppercase(), &jeton, 0),
            Err(ErreurBoite::IdInvalide)
        );
        assert_eq!(
            b.deposer(&id, &jeton, b"court"),
            Err(ErreurBoite::EnveloppeInvalide)
        );
        assert_eq!(
            b.deposer(&id, &jeton, &vec![1; ENVELOPPE_MAX + 1]),
            Err(ErreurBoite::EnveloppeInvalide)
        );
        // Un dépôt refusé n'a rien écrit, et ne vole pas une boîte inconnue.
        assert_eq!(b.lire(&id, &jeton, 0).unwrap().len(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn plafond_de_stockage_refuse_les_depots() {
        let (b, d) = boite_temp();
        let b = b.avec_plafond(200 * 1024);
        let (id, jeton) = (id_boite(&cle(1)), jeton_boite(&cle(1)));
        let e = sceller(&cle(1), 0, &"x".repeat(50_000), "b").unwrap();
        let mut acceptes = 0;
        while b.deposer(&id, &jeton, &e).is_ok() {
            acceptes += 1;
            assert!(acceptes < 10, "le plafond doit finir par refuser");
        }
        assert!(acceptes >= 1);
        assert_eq!(b.deposer(&id, &jeton, &e), Err(ErreurBoite::Pleine));
        assert_eq!(b.lire(&id, &jeton, 0).unwrap().len(), acceptes);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn la_boite_est_en_ajout_seul_et_limite_la_lecture() {
        let (b, d) = boite_temp();
        let (id, jeton) = (id_boite(&cle(1)), jeton_boite(&cle(1)));
        let e = sceller(&cle(1), 0, "a", "b").unwrap();
        for _ in 0..LECTURE_MAX + 3 {
            b.deposer(&id, &jeton, &e).unwrap();
        }
        assert_eq!(b.lire(&id, &jeton, 0).unwrap().len(), LECTURE_MAX);
        let db = b.db.lock().unwrap();
        assert!(db.execute("DELETE FROM enveloppes", []).is_err());
        assert!(db.execute("UPDATE boites SET jeton_hash='x'", []).is_err());
        drop(db);
        std::fs::remove_dir_all(d).unwrap();
    }

    fn ouverte() -> (Boite, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!(
            "pointage-boite-abo-{}-{}",
            std::process::id(),
            crate::journal::now_ms()
        ));
        std::fs::create_dir_all(&d).unwrap();
        (Boite::ouvrir(&d.join("boite.sqlite")).unwrap(), d)
    }

    fn abo(endpoint: &str, auth: &str) -> Abonnement {
        Abonnement {
            rang: 0,
            endpoint: endpoint.into(),
            p256dh: "p".into(),
            auth: auth.into(),
        }
    }

    #[test]
    fn abonnements_remplacement_retrait_et_limite() {
        let (b, d) = ouverte();
        let (id, jt) = (id_boite(&cle(1)), jeton_boite(&cle(1)));
        b.abonner(&id, &jt, &abo("https://a/1", "x")).unwrap();
        b.abonner(&id, &jt, &abo("https://a/1", "x")).unwrap();
        assert_eq!(
            b.abonnements_actifs(&id).unwrap().len(),
            1,
            "identique : rien d'ajouté"
        );
        b.abonner(&id, &jt, &abo("https://a/1", "y")).unwrap();
        let actifs = b.abonnements_actifs(&id).unwrap();
        assert_eq!(
            (actifs.len(), actifs[0].auth.as_str()),
            (1, "y"),
            "la plus récente fait foi"
        );
        assert_eq!(
            b.abonner(&id, &jeton_boite(&cle(2)), &abo("https://a/2", "x")),
            Err(ErreurBoite::JetonRefuse)
        );
        b.retirer_abonnement(actifs[0].rang).unwrap();
        assert!(b.abonnements_actifs(&id).unwrap().is_empty());
        b.abonner(&id, &jt, &abo("https://a/1", "y")).unwrap();
        assert_eq!(
            b.abonnements_actifs(&id).unwrap().len(),
            1,
            "réabonnement après retrait"
        );
        for i in 0..ABONNEMENTS_MAX - 1 {
            b.abonner(&id, &jt, &abo(&format!("https://b/{i}"), "x"))
                .unwrap();
        }
        assert_eq!(
            b.abonner(&id, &jt, &abo("https://c/", "x")),
            Err(ErreurBoite::TropDAbonnements)
        );
        b.abonner(&id, &jt, &abo("https://b/0", "z")).unwrap();
        let db = b.db.lock().unwrap();
        assert!(db.execute("DELETE FROM abonnements", []).is_err());
        assert!(
            db.execute("UPDATE abonnements_retires SET retire_le=0", [])
                .is_err()
        );
        drop(db);
        std::fs::remove_dir_all(d).unwrap();
    }
}
