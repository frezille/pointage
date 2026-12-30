//! Un objet par boîte : jeton, enveloppes en ajout seul, fichiers à durée de vie,
//! quota, et compteur de requêtes qui règle le rythme de synchro des téléphones.

use crate::regles::*;
use serde_json::{Value, json};
use std::cell::Cell;
use worker::SqlStorageValue as V;
use worker::*;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS etat (
  id INTEGER PRIMARY KEY CHECK (id = 1), jeton_hash TEXT NOT NULL,
  octets INTEGER NOT NULL DEFAULT 0, jour INTEGER NOT NULL DEFAULT 0,
  requetes INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS enveloppes (
  rang INTEGER PRIMARY KEY, recu_le INTEGER NOT NULL, donnees BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS fichiers (
  nom TEXT PRIMARY KEY, donnees BLOB NOT NULL, depose_le INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS fichiers_depose_le ON fichiers (depose_le);
CREATE TABLE IF NOT EXISTS fichiers_expires (
  nom TEXT PRIMARY KEY, expire_le INTEGER NOT NULL);
CREATE TRIGGER IF NOT EXISTS enveloppes_pas_de_modif BEFORE UPDATE ON enveloppes
  BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS enveloppes_pas_de_suppr BEFORE DELETE ON enveloppes
  BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS fichiers_pas_de_modif BEFORE UPDATE ON fichiers
  BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS expires_pas_de_modif BEFORE UPDATE ON fichiers_expires
  BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS expires_pas_de_suppr BEFORE DELETE ON fichiers_expires
  BEGIN SELECT RAISE(ABORT, 'ajout seul'); END;";

/// Le compteur de requêtes n'est écrit qu'une fois sur N : une écriture par requête
/// épuiserait le quota de lignes écrites aussi vite que celui de requêtes.
const PERSISTER_TOUS_LES: u32 = 25;

/// Refus renvoyé tel quel au téléphone : code et message sobre (CLAUDE.md, section 6).
struct Refus(u16, &'static str);

impl From<worker::Error> for Refus {
    fn from(e: worker::Error) -> Self {
        console_error!("boîte : {e}");
        Refus(500, "erreur interne")
    }
}

type Lignes = Vec<Vec<V>>;

fn entier(v: &V) -> i64 {
    match v {
        V::Integer(i) => *i,
        V::Float(f) => *f as i64,
        _ => 0,
    }
}

fn texte(v: &V) -> String {
    match v {
        V::String(s) => s.clone(),
        _ => String::new(),
    }
}

#[durable_object]
pub struct Boite {
    state: State,
    env: Env,
    sql: SqlStorage,
    /// Les tables existent : la boîte a reçu au moins un dépôt.
    pret: Cell<bool>,
    jour: Cell<u64>,
    requetes: Cell<u32>,
    depuis_ecriture: Cell<u32>,
    lus: Cell<usize>,
    ecrits: Cell<usize>,
}

impl DurableObject for Boite {
    fn new(state: State, env: Env) -> Self {
        let sql = state.storage().sql();
        let b = Self {
            state,
            env,
            sql,
            pret: Cell::new(false),
            jour: Cell::new(0),
            requetes: Cell::new(0),
            depuis_ecriture: Cell::new(0),
            lus: Cell::new(0),
            ecrits: Cell::new(0),
        };
        // Une boîte inconnue ne crée rien : lire un identifiant au hasard n'écrit pas.
        if let Ok(l) = b.q(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'etat'",
            vec![],
        ) {
            b.pret.set(!l.is_empty());
        }
        if b.pret.get()
            && let Ok(l) = b.q("SELECT jour, requetes FROM etat", vec![])
            && let Some(l) = l.first()
        {
            b.jour.set(entier(&l[0]) as u64);
            b.requetes.set(entier(&l[1]) as u32);
        }
        b
    }

    async fn fetch(&self, req: Request) -> Result<Response> {
        self.lus.set(0);
        self.ecrits.set(0);
        self.compter();
        let mut rep = match self.router(req).await {
            Ok(r) => r,
            Err(Refus(code, message)) => {
                Response::from_json(&json!({ "erreur": message }))?.with_status(code)
            }
        };
        let h = rep.headers_mut();
        h.set(
            "x-pointage-delai",
            &delai_conseille(self.requetes.get(), self.budget()).to_string(),
        )?;
        if self.reglage("POINTAGE_MESURES", 0) == 1 {
            h.set(
                "x-pointage-mesure",
                &format!(
                    "lus={};ecrits={};requetes={}",
                    self.lus.get(),
                    self.ecrits.get(),
                    self.requetes.get()
                ),
            )?;
        }
        Ok(rep)
    }

    /// Purge des fichiers plus vieux que leur durée de vie (ADR 0015), puis
    /// reprogrammation à la date du prochain à expirer : aucun réveil pour rien.
    async fn alarm(&self) -> Result<Response> {
        let duree = self.duree_fichiers_ms();
        if !self.pret.get() || duree == 0 {
            return Response::ok("rien");
        }
        let maintenant = Date::now().as_millis() as i64;
        let avant = maintenant - duree;
        let l = self.q(
            "SELECT COALESCE(SUM(LENGTH(donnees)), 0) FROM fichiers WHERE depose_le < ?",
            vec![avant.into()],
        )?;
        let libere = l.first().map_or(0, |l| entier(&l[0]));
        self.q(
            "INSERT OR IGNORE INTO fichiers_expires (nom, expire_le)
             SELECT nom, ? FROM fichiers WHERE depose_le < ?",
            vec![maintenant.into(), avant.into()],
        )?;
        self.q(
            "DELETE FROM fichiers WHERE depose_le < ?",
            vec![avant.into()],
        )?;
        self.q(
            "UPDATE etat SET octets = MAX(octets - ?, 0)",
            vec![libere.into()],
        )?;
        let l = self.q("SELECT MIN(depose_le) FROM fichiers", vec![])?;
        if let Some(plus_vieux) = l.first().map(|l| entier(&l[0])).filter(|d| *d > 0) {
            let dans = (plus_vieux + duree - maintenant).max(self.pas_minimal_ms());
            // Un entier est un délai en ms à partir de maintenant, pas une date (worker 0.10).
            self.state.storage().set_alarm(dans).await?;
        }
        Response::ok("purgé")
    }
}

impl Boite {
    /// Une requête SQL ; compte les lignes lues et écrites pour les mesures.
    fn q(&self, sql: &str, b: Vec<V>) -> Result<Lignes> {
        let c = self.sql.exec(sql, b)?;
        let lignes = c.raw().collect::<Result<Lignes>>()?;
        self.lus.set(self.lus.get() + c.rows_read());
        self.ecrits.set(self.ecrits.get() + c.rows_written());
        Ok(lignes)
    }

    fn reglage(&self, nom: &str, defaut: u32) -> u32 {
        self.env
            .var(nom)
            .ok()
            .and_then(|v| v.to_string().parse().ok())
            .unwrap_or(defaut)
    }

    /// Durée de vie des fichiers en ms ; 0 = jamais. POINTAGE_ESSAI_FICHIERS_MS la
    /// remplace pour les essais seulement (une purge en secondes plutôt qu'en jours).
    fn duree_fichiers_ms(&self) -> i64 {
        match self.reglage("POINTAGE_ESSAI_FICHIERS_MS", 0) {
            0 => self.reglage("POINTAGE_BOITE_FICHIERS_JOURS", 30) as i64 * 86_400_000,
            ms => ms as i64,
        }
    }

    /// Délai minimal avant la purge suivante : une minute, sauf en essai.
    fn pas_minimal_ms(&self) -> i64 {
        (self.duree_fichiers_ms() / 2).clamp(500, 60_000)
    }

    fn budget(&self) -> u32 {
        self.reglage("POINTAGE_REQUETES_JOUR", 5000)
    }

    /// Compte la requête du jour (UTC) ; écrit le compteur une fois sur N seulement.
    fn compter(&self) {
        let j = jour(Date::now().as_millis());
        if j != self.jour.get() {
            self.jour.set(j);
            self.requetes.set(0);
            self.depuis_ecriture.set(PERSISTER_TOUS_LES);
        }
        self.requetes.set(self.requetes.get().saturating_add(1));
        self.depuis_ecriture.set(self.depuis_ecriture.get() + 1);
        if self.pret.get() && self.depuis_ecriture.get() >= PERSISTER_TOUS_LES {
            self.depuis_ecriture.set(0);
            let _ = self.q(
                "UPDATE etat SET jour = ?, requetes = ?",
                vec![
                    (self.jour.get() as i64).into(),
                    (self.requetes.get() as i64).into(),
                ],
            );
        }
    }

    async fn router(&self, mut req: Request) -> std::result::Result<Response, Refus> {
        let url = req.url()?;
        let segments: Vec<&str> = url.path().trim_start_matches('/').split('/').collect();
        let depuis = url
            .query_pairs()
            .find(|(k, _)| k == "depuis")
            .and_then(|(_, v)| v.parse::<i64>().ok())
            .unwrap_or(0);
        let jeton = jeton(&req)?;
        let methode = req.method();
        match (methode, &segments[2..]) {
            (Method::Get, []) => self.lire(&jeton, depuis),
            (Method::Post, []) => {
                let octets = corps(&mut req, ENVELOPPE_MAX).await?;
                self.deposer(segments[1], &jeton, octets).await
            }
            (Method::Get, ["attendre"]) => self.rang_courant(&jeton),
            (Method::Put, ["fichiers", nom]) => {
                if !id_valide(nom) {
                    return Err(Refus(400, "enveloppe invalide"));
                }
                let octets = corps(&mut req, FICHIER_MAX).await?;
                self.deposer_fichier(segments[1], &jeton, nom, octets).await
            }
            (Method::Get, ["fichiers", nom]) => self.lire_fichier(&jeton, nom),
            _ => Err(Refus(405, "méthode non permise")),
        }
    }

    /// Jeton correct pour cette boîte ; Ok(false) quand elle n'existe pas encore.
    fn controler(&self, jeton: &str) -> std::result::Result<bool, Refus> {
        if !self.pret.get() {
            return Ok(false);
        }
        let l = self.q("SELECT jeton_hash FROM etat", vec![])?;
        let Some(h) = l.first().map(|l| texte(&l[0])) else {
            return Ok(false);
        };
        if egaux(&h, &hash_jeton(jeton)) {
            Ok(true)
        } else {
            Err(Refus(401, "jeton refusé"))
        }
    }

    fn limiter_lecture(&self) -> std::result::Result<(), Refus> {
        if lecture_refusee(self.requetes.get(), self.budget()) {
            Err(Refus(429, "trop de requêtes, réessayer plus tard"))
        } else {
            Ok(())
        }
    }

    /// Premier dépôt : inscrit la boîte à l'annuaire (limite du nombre de boîtes),
    /// crée les tables et fixe le jeton. Aucun `await` entre la vérification et
    /// l'écriture qui suivent : un seul dépôt à la fois y passe.
    async fn assurer(&self, id: &str, jeton: &str) -> std::result::Result<(), Refus> {
        if self.pret.get() {
            return Ok(());
        }
        let max = self.reglage("POINTAGE_BOITE_MAX", 10);
        let url = format!("https://annuaire/inscrire?id={id}&max={max}");
        let rep = self
            .env
            .durable_object("ANNUAIRE")?
            .id_from_name("annuaire")?
            .get_stub()?
            .fetch_with_str(&url)
            .await?;
        match rep.status_code() {
            200 => {}
            507 => return Err(Refus(507, "trop de boîtes sur ce serveur")),
            _ => return Err(Refus(500, "erreur interne")),
        }
        if !self.pret.get() {
            self.q(SCHEMA, vec![])?;
            self.q(
                "INSERT OR IGNORE INTO etat (id, jeton_hash, jour, requetes) VALUES (1, ?, ?, ?)",
                vec![
                    hash_jeton(jeton).into(),
                    (self.jour.get() as i64).into(),
                    (self.requetes.get() as i64).into(),
                ],
            )?;
            self.pret.set(true);
        }
        Ok(())
    }

    /// Octets occupés par la boîte, plus `ajout`, doivent tenir dans son quota.
    fn controler_quota(&self, ajout: usize) -> std::result::Result<(), Refus> {
        let quota = self.reglage("POINTAGE_BOITE_QUOTA_MO", 200) as i64 * 1024 * 1024;
        let l = self.q("SELECT octets FROM etat", vec![])?;
        let occupe = l.first().map_or(0, |l| entier(&l[0]));
        if occupe + ajout as i64 > quota {
            Err(Refus(507, "boîte aux lettres pleine"))
        } else {
            Ok(())
        }
    }

    async fn deposer(
        &self,
        id: &str,
        jeton: &str,
        octets: Vec<u8>,
    ) -> std::result::Result<Response, Refus> {
        if !enveloppe_valide(&octets, ENVELOPPE_MAX) {
            return Err(Refus(400, "enveloppe invalide"));
        }
        self.assurer(id, jeton).await?;
        self.controler(jeton)?;
        self.controler_quota(octets.len())?;
        let taille = octets.len() as i64;
        let l = self.q(
            "INSERT INTO enveloppes (recu_le, donnees) VALUES (?, ?) RETURNING rang",
            vec![(Date::now().as_millis() as i64).into(), V::Blob(octets)],
        )?;
        let rang = l.first().map_or(0, |l| entier(&l[0]));
        self.q("UPDATE etat SET octets = octets + ?", vec![taille.into()])?;
        Ok(Response::from_json(&json!({ "rang": rang }))?)
    }

    /// Enveloppes au-delà de `depuis`, en hexadécimal. Deux requêtes : les tailles
    /// d'abord, pour ne charger en mémoire que ce qui tient dans la réponse.
    fn lire(&self, jeton: &str, depuis: i64) -> std::result::Result<Response, Refus> {
        self.limiter_lecture()?;
        if !self.controler(jeton)? {
            return Ok(Response::from_json(&json!({ "enveloppes": [] }))?);
        }
        let tailles: Vec<(i64, usize)> = self
            .q(
                "SELECT rang, LENGTH(donnees) FROM enveloppes WHERE rang > ? ORDER BY rang LIMIT ?",
                vec![depuis.into(), (LECTURE_MAX as i64 + 1).into()],
            )?
            .iter()
            .map(|l| (entier(&l[0]), entier(&l[1]) as usize))
            .collect();
        let n = tenir_dans_reponse(&tailles);
        let Some(derniere) = tailles.get(n.wrapping_sub(1)).filter(|_| n > 0) else {
            return Ok(Response::from_json(&json!({ "enveloppes": [] }))?);
        };
        let lignes = self.q(
            "SELECT rang, LOWER(HEX(donnees)) FROM enveloppes
             WHERE rang > ? AND rang <= ? ORDER BY rang",
            vec![depuis.into(), derniere.0.into()],
        )?;
        let enveloppes: Vec<Value> = lignes
            .iter()
            .map(|l| json!({ "rang": entier(&l[0]), "enveloppe": texte(&l[1]) }))
            .collect();
        Ok(Response::from_json(&json!({ "enveloppes": enveloppes }))?)
    }

    /// Dernier rang, sans attendre : le téléphone revient après `x-pointage-delai`.
    fn rang_courant(&self, jeton: &str) -> std::result::Result<Response, Refus> {
        self.limiter_lecture()?;
        if !self.controler(jeton)? {
            return Ok(Response::from_json(&json!({ "rang": 0 }))?);
        }
        let l = self.q("SELECT COALESCE(MAX(rang), 0) FROM enveloppes", vec![])?;
        let rang = l.first().map_or(0, |l| entier(&l[0]));
        Ok(Response::from_json(&json!({ "rang": rang }))?)
    }

    async fn deposer_fichier(
        &self,
        id: &str,
        jeton: &str,
        nom: &str,
        octets: Vec<u8>,
    ) -> std::result::Result<Response, Refus> {
        if !enveloppe_valide(&octets, FICHIER_MAX) {
            return Err(Refus(400, "enveloppe invalide"));
        }
        self.assurer(id, jeton).await?;
        self.controler(jeton)?;
        let present = self.q("SELECT 1 FROM fichiers WHERE nom = ?", vec![nom.into()])?;
        if present.is_empty() {
            self.controler_quota(octets.len())?;
            let taille = octets.len() as i64;
            let maintenant = Date::now().as_millis() as i64;
            self.q(
                "INSERT INTO fichiers (nom, donnees, depose_le) VALUES (?, ?, ?)",
                vec![nom.into(), V::Blob(octets), maintenant.into()],
            )?;
            self.q("UPDATE etat SET octets = octets + ?", vec![taille.into()])?;
            let duree = self.duree_fichiers_ms();
            if duree > 0 && self.state.storage().get_alarm().await?.is_none() {
                self.state.storage().set_alarm(duree).await?;
            }
        }
        Ok(Response::from_json(&json!({ "ok": true }))?)
    }

    /// 404 tant que le fichier n'est pas déposé, 410 s'il a été purgé (ADR 0015).
    fn lire_fichier(&self, jeton: &str, nom: &str) -> std::result::Result<Response, Refus> {
        if !id_valide(nom) {
            return Err(Refus(400, "enveloppe invalide"));
        }
        self.limiter_lecture()?;
        if !self.controler(jeton)? {
            return Err(Refus(404, "fichier absent"));
        }
        let l = self.q(
            "SELECT donnees FROM fichiers WHERE nom = ?",
            vec![nom.into()],
        )?;
        if let Some(V::Blob(octets)) = l.first().and_then(|l| l.first()) {
            let mut rep = Response::from_bytes(octets.clone())?;
            rep.headers_mut()
                .set("content-type", "application/octet-stream")?;
            return Ok(rep);
        }
        let expire = self.q(
            "SELECT 1 FROM fichiers_expires WHERE nom = ?",
            vec![nom.into()],
        )?;
        if expire.is_empty() {
            Err(Refus(404, "fichier absent"))
        } else {
            Err(Refus(410, "fichier expiré"))
        }
    }
}

/// En-tête `x-pointage-jeton` : 401 s'il manque ou s'il est mal formé.
fn jeton(req: &Request) -> std::result::Result<String, Refus> {
    let j = req
        .headers()
        .get("x-pointage-jeton")?
        .ok_or(Refus(401, "jeton manquant"))?;
    if id_valide(&j) {
        Ok(j)
    } else {
        Err(Refus(401, "jeton refusé"))
    }
}

/// Corps de la requête, refusé avant lecture s'il annonce plus que `max`.
async fn corps(req: &mut Request, max: usize) -> std::result::Result<Vec<u8>, Refus> {
    let annonce = req
        .headers()
        .get("content-length")?
        .and_then(|v| v.parse::<usize>().ok());
    if annonce.is_some_and(|n| n > max) {
        return Err(Refus(400, "enveloppe invalide"));
    }
    let octets = req.bytes().await?;
    if octets.len() > max {
        return Err(Refus(400, "enveloppe invalide"));
    }
    Ok(octets)
}
