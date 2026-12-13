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

/// Chiffre un événement (charge + signature) avec la clé de son époque, pour la
/// boîte d'identifiant `id` (dérivé de la clé d'époque 0, ADR 0014).
pub fn sceller(
    cle: &[u8],
    epoque: u32,
    id: &str,
    charge: &str,
    sig: &str,
) -> Result<Vec<u8>, String> {
    let clair = json!({ "charge": charge, "sig": sig }).to_string();
    sceller_octets(cle, epoque, id.as_bytes(), clair.as_bytes())
}

/// Trousseau (ADR 0014) : la clé de l'époque précédente, scellée par celle de
/// l'époque `epoque`. Qui détient la clé courante remonte ainsi l'historique.
pub fn sceller_trousseau(
    cle: &[u8],
    epoque: u32,
    id: &str,
    epoque_prec: u32,
    cle_prec: &[u8],
) -> Result<Vec<u8>, String> {
    let clair = json!({ "trousseau": epoque_prec, "cle": hex::encode(cle_prec) }).to_string();
    sceller_octets(cle, epoque, id.as_bytes(), clair.as_bytes())
}

/// Contenu d'une enveloppe d'événement ou de trousseau.
#[derive(Debug, PartialEq)]
pub enum Contenu {
    /// (charge, signature) d'un événement, signature PAS vérifiée : c'est
    /// l'admission du journal qui s'en charge.
    Evenement(String, String),
    /// (époque, clé) d'une époque précédente.
    Trousseau(u32, Vec<u8>),
}

/// Ouvre une enveloppe de la boîte `id` avec une clé.
pub fn ouvrir(cle: &[u8], id: &str, enveloppe: &[u8]) -> Result<Contenu, String> {
    let clair = ouvrir_octets(cle, id.as_bytes(), enveloppe)?;
    let v: Value = serde_json::from_slice(&clair).map_err(|_| "enveloppe mal formée")?;
    if let (Some(e), Some(c)) = (v["trousseau"].as_u64(), v["cle"].as_str()) {
        let c = hex::decode(c).ok().filter(|c| c.len() == 32);
        let e = u32::try_from(e).ok();
        return match (e, c) {
            (Some(e), Some(c)) => Ok(Contenu::Trousseau(e, c)),
            _ => Err("enveloppe mal formée".into()),
        };
    }
    match (v["charge"].as_str(), v["sig"].as_str()) {
        (Some(c), Some(s)) => Ok(Contenu::Evenement(c.to_string(), s.to_string())),
        _ => Err("enveloppe mal formée".into()),
    }
}

/// Remet une clé d'époque à un membre (ADR 0014) : X25519 entre une clé
/// éphémère et la clé Ed25519 du membre convertie en Montgomery, clé dérivée
/// par SHA-256, puis XChaCha20-Poly1305. Rend hex(éphémère 32 | nonce 24 | chiffré).
pub fn remettre_cle(destinataire_hex: &str, secret: &[u8]) -> Result<String, String> {
    let dest: [u8; 32] = hex::decode(destinataire_hex)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or("clé de membre invalide")?;
    let dest = ed25519_dalek::VerifyingKey::from_bytes(&dest)
        .map_err(|_| "clé de membre invalide")?
        .to_montgomery();
    let eph = ed25519_dalek::SigningKey::from_bytes(&aleatoire::<32>());
    let eph_pub = eph.verifying_key().to_montgomery();
    let partage = dest.mul_clamped(eph.to_scalar_bytes());
    let k = cle_de_remise(&eph_pub.0, &dest.0, &partage.0);
    let nonce = aleatoire::<24>();
    let chiffre = chiffre(&k)?
        .encrypt(&XNonce::from(nonce), secret)
        .map_err(|_| "chiffrement impossible".to_string())?;
    Ok(hex::encode([&eph_pub.0[..], &nonce, &chiffre].concat()))
}

/// Retrouve une clé remise à `moi` par `remettre_cle`.
pub fn recuperer_cle(moi: &ed25519_dalek::SigningKey, remise_hex: &str) -> Result<Vec<u8>, String> {
    let b = hex::decode(remise_hex).map_err(|_| "remise mal formée")?;
    if b.len() <= 56 {
        return Err("remise mal formée".into());
    }
    // Point éphémère : même type que celui de to_montgomery, champ public.
    let mien = moi.verifying_key().to_montgomery();
    let mut eph = mien;
    eph.0.copy_from_slice(&b[..32]);
    let partage = eph.mul_clamped(moi.to_scalar_bytes());
    let k = cle_de_remise(&eph.0, &mien.0, &partage.0);
    let nonce: [u8; 24] = b[32..56].try_into().map_err(|_| "remise mal formée")?;
    chiffre(&k)?
        .decrypt(&XNonce::from(nonce), &b[56..])
        .map_err(|_| "remise illisible".to_string())
}

fn cle_de_remise(eph: &[u8; 32], dest: &[u8; 32], partage: &[u8; 32]) -> [u8; 32] {
    Sha256::new()
        .chain_update(b"pointage-cle-v1")
        .chain_update(eph)
        .chain_update(dest)
        .chain_update(partage)
        .finalize()
        .into()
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
    /// Le plafond de stockage du serveur, ou le quota de la boîte, est atteint.
    Pleine,
    /// Le serveur héberge déjà le nombre maximal de boîtes.
    TropDeBoites,
    /// Abonnement aux réveils mal formé ou vers une destination refusée.
    AbonnementInvalide,
    /// Trop d'abonnements actifs pour cette boîte.
    TropDAbonnements,
    /// Le fichier a été déposé puis purgé après sa durée de vie (ADR 0015).
    FichierExpire,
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
            Self::TropDeBoites => "trop de boîtes sur ce serveur",
            Self::AbonnementInvalide => "abonnement invalide",
            Self::TropDAbonnements => "trop d'abonnements",
            Self::FichierExpire => "fichier expiré",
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
    /// Octets au plus par boîte (enveloppes et fichiers).
    quota: u64,
    /// Nombre maximal de boîtes : sans lui, n'importe qui pourrait créer des
    /// boîtes jusqu'au plafond et bloquer celle de l'équipe.
    boites_max: i64,
}

/// Totaux de la boîte pour les métriques, tous serveurs confondus.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Statistiques {
    pub octets_enveloppes: i64,
    pub octets_fichiers: i64,
    pub fichiers: i64,
    pub fichiers_expires: i64,
    pub boites: i64,
    pub boites_pres_du_quota: i64,
    pub abonnements_actifs: i64,
    pub octets_base: i64,
}

/// Plafond par défaut de la base des boîtes : 1 Gio.
pub const PLAFOND_DEFAUT: u64 = 1024 * 1024 * 1024;
/// Quota par défaut d'une boîte : le plafond entier (une seule équipe).
pub const QUOTA_DEFAUT: u64 = PLAFOND_DEFAUT;
/// Nombre de boîtes par défaut : une entreprise n'en utilise qu'une (ADR 0014,
/// adresse fixe), la marge couvre les essais et une réinstallation.
pub const BOITES_MAX_DEFAUT: i64 = 10;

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
        Self::migrer_memoire_courte(&db).map_err(|e| e.to_string())?;
        Ok(Self {
            db: Mutex::new(db),
            plafond: PLAFOND_DEFAUT,
            quota: QUOTA_DEFAUT,
            boites_max: BOITES_MAX_DEFAUT,
        })
    }

    /// ADR 0015 : les fichiers expirent. Date de dépôt (celle de la migration
    /// pour les fichiers déjà là, pour que rien n'expire avant N jours), purge
    /// permise, et noms des fichiers purgés gardés pour répondre « expiré ».
    fn migrer_memoire_courte(db: &Connection) -> rusqlite::Result<()> {
        let a_la_colonne: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('fichiers') WHERE name='depose_le')",
            [],
            |r| r.get(0),
        )?;
        if !a_la_colonne {
            // Une valeur par défaut d'ALTER TABLE doit être une constante : on l'écrit dans la requête.
            db.execute_batch(&format!(
                "ALTER TABLE fichiers ADD COLUMN depose_le INTEGER NOT NULL DEFAULT {}",
                crate::journal::now_ms()
            ))?;
        }
        db.execute_batch(
            "DROP TRIGGER IF EXISTS fichiers_pas_de_suppr;
             CREATE INDEX IF NOT EXISTS fichiers_depose_le ON fichiers (depose_le);
             CREATE TABLE IF NOT EXISTS fichiers_expires (
               boite TEXT NOT NULL, nom TEXT NOT NULL, expire_le INTEGER NOT NULL,
               PRIMARY KEY (boite, nom));
             CREATE TRIGGER IF NOT EXISTS expires_pas_de_modif BEFORE UPDATE ON fichiers_expires
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             CREATE TRIGGER IF NOT EXISTS expires_pas_de_suppr BEFORE DELETE ON fichiers_expires
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;",
        )
    }

    /// Supprime les fichiers déposés avant `avant_ms` et retient leurs noms ;
    /// renvoie le nombre de fichiers purgés. Les enveloppes ne sont jamais touchées.
    pub fn purger_fichiers(&self, avant_ms: i64) -> Result<usize, ErreurBoite> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db.execute_batch("BEGIN IMMEDIATE")?;
        let r = (|| {
            db.execute(
                "INSERT OR IGNORE INTO fichiers_expires (boite, nom, expire_le)
                 SELECT boite, nom, ?2 FROM fichiers WHERE depose_le < ?1",
                params![avant_ms, crate::journal::now_ms()],
            )?;
            Ok(db.execute("DELETE FROM fichiers WHERE depose_le < ?1", [avant_ms])?)
        })();
        db.execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        r
    }

    /// Agrégats sur tout le serveur, pour les métriques (ADR 0015) : jamais
    /// rien par boîte, seulement des totaux.
    pub fn statistiques(&self) -> Result<Statistiques, ErreurBoite> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let somme =
            |sql: &str| -> Result<i64, ErreurBoite> { Ok(db.query_row(sql, [], |r| r.get(0))?) };
        // Une boîte est « près du quota » au-delà de 80 % ; on ne compte que leur nombre.
        let pres_du_quota = db.query_row(
            "SELECT COUNT(*) FROM (SELECT boite, SUM(t) AS total FROM (
               SELECT boite, LENGTH(donnees) AS t FROM enveloppes
               UNION ALL SELECT boite, LENGTH(donnees) FROM fichiers) GROUP BY boite)
             WHERE total * 5 > ?1 * 4",
            [self.quota as i64],
            |r| r.get(0),
        )?;
        Ok(Statistiques {
            octets_enveloppes: somme("SELECT COALESCE(SUM(LENGTH(donnees)), 0) FROM enveloppes")?,
            octets_fichiers: somme("SELECT COALESCE(SUM(LENGTH(donnees)), 0) FROM fichiers")?,
            fichiers: somme("SELECT COUNT(*) FROM fichiers")?,
            fichiers_expires: somme("SELECT COUNT(*) FROM fichiers_expires")?,
            boites: somme("SELECT COUNT(*) FROM boites")?,
            boites_pres_du_quota: pres_du_quota,
            abonnements_actifs: somme(
                "SELECT COUNT(*) FROM abonnements a
                 WHERE a.rang = (SELECT MAX(rang) FROM abonnements b
                                 WHERE b.boite = a.boite AND b.endpoint = a.endpoint)
                   AND NOT EXISTS (SELECT 1 FROM abonnements_retires r WHERE r.abonnement = a.rang)",
            )?,
            octets_base: Self::taille(&db)? as i64,
        })
    }

    pub fn avec_plafond(mut self, octets: u64) -> Self {
        self.plafond = octets;
        self
    }

    pub fn avec_quota(mut self, octets: u64) -> Self {
        self.quota = octets;
        self
    }

    pub fn avec_boites_max(mut self, n: i64) -> Self {
        self.boites_max = n;
        self
    }

    /// Refuse un dépôt qui créerait une boîte de trop, ou dépasserait le quota de la sienne.
    fn controler_place(&self, db: &Connection, id: &str, taille: usize) -> Result<(), ErreurBoite> {
        let existe: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM boites WHERE id=?1)",
            [id],
            |r| r.get(0),
        )?;
        if !existe {
            let n: i64 = db.query_row("SELECT COUNT(*) FROM boites", [], |r| r.get(0))?;
            if n >= self.boites_max {
                return Err(ErreurBoite::TropDeBoites);
            }
        }
        let occupe: i64 = db.query_row(
            "SELECT (SELECT COALESCE(SUM(LENGTH(donnees)), 0) FROM enveloppes WHERE boite=?1)
                  + (SELECT COALESCE(SUM(LENGTH(donnees)), 0) FROM fichiers WHERE boite=?1)",
            [id],
            |r| r.get(0),
        )?;
        if occupe.max(0) as u64 + taille as u64 > self.quota {
            return Err(ErreurBoite::Pleine);
        }
        Ok(())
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
            self.controler_place(&db, id, octets.len())?;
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
            self.controler_place(&db, id, octets.len())?;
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
                "INSERT INTO fichiers (boite, nom, donnees, depose_le) VALUES (?1, ?2, ?3, ?4)",
                params![id, nom, octets, crate::journal::now_ms()],
            )?;
            Ok(())
        })();
        db.execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        r
    }

    /// Fichier chiffré de la boîte, None s'il n'est pas (encore) déposé,
    /// `FichierExpire` s'il a été purgé (et pas redéposé depuis).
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
        let donnees: Option<Vec<u8>> = db
            .query_row(
                "SELECT donnees FROM fichiers WHERE boite=?1 AND nom=?2",
                params![id, nom],
                |r| r.get(0),
            )
            .optional()?;
        if donnees.is_some() {
            return Ok(donnees);
        }
        let expire: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM fichiers_expires WHERE boite=?1 AND nom=?2)",
            params![id, nom],
            |r| r.get(0),
        )?;
        if expire {
            return Err(ErreurBoite::FichierExpire);
        }
        Ok(None)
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
    fn cle_remise_a_un_membre_et_a_lui_seul() {
        let moi = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let autre = ed25519_dalek::SigningKey::from_bytes(&[8; 32]);
        let r = remettre_cle(&hex::encode(moi.verifying_key().to_bytes()), &cle(3)).unwrap();
        assert_eq!(recuperer_cle(&moi, &r).unwrap(), cle(3).to_vec());
        assert!(recuperer_cle(&autre, &r).is_err());
        assert!(recuperer_cle(&moi, &r[..100]).is_err());
    }

    #[test]
    fn trousseau_aller_retour() {
        let id = id_boite(&cle(0));
        let e = sceller_trousseau(&cle(2), 2, &id, 1, &cle(1)).unwrap();
        assert_eq!(epoque(&e), Some(2));
        assert_eq!(
            ouvrir(&cle(2), &id, &e).unwrap(),
            Contenu::Trousseau(1, cle(1).to_vec())
        );
        assert!(ouvrir(&cle(1), &id, &e).is_err());
    }

    #[test]
    fn aller_retour() {
        let e = sceller(&cle(1), 0, &id_boite(&cle(1)), "{\"a\":1}", "abcd").unwrap();
        assert_eq!(e[0], 1);
        assert_eq!(epoque(&e), Some(0));
        assert_eq!(
            ouvrir(&cle(1), &id_boite(&cle(1)), &e).unwrap(),
            Contenu::Evenement("{\"a\":1}".to_string(), "abcd".to_string())
        );
        // Nonce aléatoire : deux scellés du même clair diffèrent.
        assert_ne!(
            e,
            sceller(&cle(1), 0, &id_boite(&cle(1)), "{\"a\":1}", "abcd").unwrap()
        );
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
        let e = sceller(&cle(1), 0, &id_boite(&cle(1)), "x", "y").unwrap();
        assert!(ouvrir(&cle(2), &id_boite(&cle(2)), &e).is_err());
    }

    #[test]
    fn enveloppe_alteree_refusee() {
        let mut e = sceller(&cle(1), 0, &id_boite(&cle(1)), "x", "y").unwrap();
        let n = e.len();
        e[n - 1] ^= 1;
        assert!(ouvrir(&cle(1), &id_boite(&cle(1)), &e).is_err());
        assert!(ouvrir(&cle(1), &id_boite(&cle(1)), &e[..10]).is_err());
        let mut v = sceller(&cle(1), 0, &id_boite(&cle(1)), "x", "y").unwrap();
        v[0] = 9;
        assert!(
            ouvrir(&cle(1), &id_boite(&cle(1)), &v).is_err(),
            "version inconnue"
        );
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
        assert!(ouvrir(&c, &id_boite(&c), &e).is_err());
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
        let e1 = sceller(&cle(1), 0, &id_boite(&cle(1)), "a", "b").unwrap();
        let e2 = sceller(&cle(1), 0, &id_boite(&cle(1)), "c", "d").unwrap();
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
        let e = sceller(&cle(1), 0, &id_boite(&cle(1)), "a", "b").unwrap();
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
    fn quota_par_boite_et_nombre_de_boites() {
        let (b, d) = boite_temp();
        let b = b.avec_quota(120 * 1024).avec_boites_max(2);
        let depot = |n: u8, taille: usize| {
            let id = id_boite(&cle(n));
            let e = sceller(&cle(n), 0, &id, &"x".repeat(taille), "b").unwrap();
            b.deposer(&id, &jeton_boite(&cle(n)), &e)
        };
        assert!(depot(1, 50_000).is_ok());
        assert!(depot(1, 50_000).is_ok());
        assert_eq!(
            depot(1, 50_000),
            Err(ErreurBoite::Pleine),
            "quota de la boîte 1"
        );
        assert!(depot(2, 50_000).is_ok(), "la boîte 2 a son propre quota");
        assert_eq!(depot(3, 100), Err(ErreurBoite::TropDeBoites));
        assert!(
            depot(2, 100).is_ok(),
            "une boîte existante n'est pas freinée"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn fichiers_purges_apres_leur_duree_puis_expires_et_redeposables() {
        let (b, d) = boite_temp();
        let k = cle(1);
        let (id, jeton) = (id_boite(&k), jeton_boite(&k));
        let h = crate::journal::sha256_hex(b"photo");
        let (nom, env) = (
            nom_fichier(&k, &h),
            sceller_fichier(&k, 0, &id, &h, b"photo").unwrap(),
        );
        let e = sceller(&k, 0, &id, "a", "b").unwrap();
        b.deposer(&id, &jeton, &e).unwrap();
        b.deposer_fichier(&id, &jeton, &nom, &env).unwrap();
        // Rien n'est assez vieux : la purge ne touche rien.
        assert_eq!(b.purger_fichiers(0).unwrap(), 0);
        assert_eq!(
            b.lire_fichier(&id, &jeton, &nom).unwrap(),
            Some(env.clone())
        );
        // Tout ce qui précède « demain » est purgé ; les enveloppes restent.
        let demain = crate::journal::now_ms() + 86_400_000;
        assert_eq!(b.purger_fichiers(demain).unwrap(), 1);
        assert_eq!(
            b.lire_fichier(&id, &jeton, &nom),
            Err(ErreurBoite::FichierExpire)
        );
        assert_eq!(b.lire(&id, &jeton, 0).unwrap().len(), 1);
        let s = b.statistiques().unwrap();
        assert_eq!(
            (s.fichiers, s.fichiers_expires, s.octets_fichiers),
            (0, 1, 0)
        );
        // Un fichier jamais déposé reste « absent », pas « expiré ».
        let autre = nom_fichier(&k, &crate::journal::sha256_hex(b"autre"));
        assert_eq!(b.lire_fichier(&id, &jeton, &autre), Ok(None));
        // Redéposé, il redevient lisible ; la purge suivante le reprend.
        b.deposer_fichier(&id, &jeton, &nom, &env).unwrap();
        assert_eq!(b.lire_fichier(&id, &jeton, &nom).unwrap(), Some(env));
        assert_eq!(b.purger_fichiers(demain).unwrap(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn migration_date_les_anciens_fichiers_du_jour_de_la_migration() {
        let d =
            std::env::temp_dir().join(format!("pointage-boite-{}", hex::encode(aleatoire::<6>())));
        std::fs::create_dir_all(&d).unwrap();
        let chemin = d.join("boite.sqlite");
        // Schéma d'avant l'ADR 0015 : pas de date de dépôt, suppression interdite.
        let db = Connection::open(&chemin).unwrap();
        db.execute_batch(
            "CREATE TABLE fichiers (boite TEXT NOT NULL, nom TEXT NOT NULL, donnees BLOB NOT NULL,
               PRIMARY KEY (boite, nom));
             CREATE TRIGGER fichiers_pas_de_suppr BEFORE DELETE ON fichiers
               BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
             INSERT INTO fichiers VALUES ('b', 'n', x'00');",
        )
        .unwrap();
        drop(db);
        let avant = crate::journal::now_ms();
        let b = Boite::ouvrir(&chemin).unwrap();
        assert_eq!(
            b.purger_fichiers(avant).unwrap(),
            0,
            "rien n'expire avant N jours"
        );
        assert_eq!(b.purger_fichiers(crate::journal::now_ms() + 1).unwrap(), 1);
        assert!(Boite::ouvrir(&chemin).is_ok(), "la migration est rejouable");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn statistiques_agregees() {
        let (b, d) = boite_temp();
        let b = b.avec_quota(1000);
        let e = sceller(&cle(1), 0, &id_boite(&cle(1)), &"x".repeat(850), "b").unwrap();
        b.deposer(&id_boite(&cle(1)), &jeton_boite(&cle(1)), &e)
            .unwrap();
        let petit = sceller(&cle(2), 0, &id_boite(&cle(2)), "a", "b").unwrap();
        b.deposer(&id_boite(&cle(2)), &jeton_boite(&cle(2)), &petit)
            .unwrap();
        let s = b.statistiques().unwrap();
        assert_eq!(s.boites, 2);
        assert_eq!(s.boites_pres_du_quota, 1);
        assert_eq!(s.octets_enveloppes, (e.len() + petit.len()) as i64);
        assert!(s.octets_base > 0);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn plafond_de_stockage_refuse_les_depots() {
        let (b, d) = boite_temp();
        let b = b.avec_plafond(200 * 1024);
        let (id, jeton) = (id_boite(&cle(1)), jeton_boite(&cle(1)));
        let e = sceller(&cle(1), 0, &id_boite(&cle(1)), &"x".repeat(50_000), "b").unwrap();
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
        let e = sceller(&cle(1), 0, &id_boite(&cle(1)), "a", "b").unwrap();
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
