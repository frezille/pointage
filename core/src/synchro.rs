//! Synchro de l'appareil avec le nœud et la boîte aux lettres (ADR 0005, 0006,
//! 0011, 0012, 0015), et autres échanges de l'appli avec le réseau : rejoindre,
//! réveils, console du nœud, rattachement (ADR 0009, 0010).
//!
//! Le cœur construit chaque requête et interprète chaque réponse ; le système ne
//! fait que porter la requête, par `Transport` (ADR 0017). L'appli suit ainsi les
//! certificats, le proxy et le VPN du téléphone.
//!
//! Le journal n'est verrouillé que le temps de chaque lecture ou écriture, jamais
//! pendant un appel réseau : l'écran reste utilisable pendant une synchro.

use crate::boite;
use crate::journal::{Journal, ListePhotos, Reception, now_ms, sha256_hex};
use crate::liens::{DefiConsole, Rattachement, lire_invitation};
use serde_json::{Value, json};
use std::sync::{Mutex, MutexGuard};

/// Délai de lecture d'une réponse ordinaire.
pub const DELAI_MS: u32 = 60_000;
/// En-tête par lequel une boîte sur Worker (ADR 0023) dit combien de secondes attendre avant la
/// prochaine synchro. La boîte Docker ne l'envoie pas : elle garde l'attente longue.
const ENTETE_DELAI: &str = "x-pointage-delai";

/// Attente longue de la boîte : elle répond au plus tard après 50 s.
pub const DELAI_ATTENTE_MS: u32 = 70_000;

/// Une requête HTTP, entièrement construite par le cœur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requete {
    pub methode: String,
    pub url: String,
    pub entetes: Vec<(String, String)>,
    pub corps: Option<Vec<u8>>,
    /// Délai de lecture ; la connexion, elle, est limitée par le système.
    pub delai_ms: u32,
}

/// Réponse brute. Le transport ne suit jamais une redirection : il la rend telle quelle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reponse {
    pub code: u16,
    pub corps: Vec<u8>,
    /// En-têtes de la réponse, noms en minuscules (le cœur n'en lit qu'un : `x-pointage-delai`).
    pub entetes: Vec<(String, String)>,
}

/// Porte une requête. Une erreur, c'est seulement « pas de réponse » (réseau, délai) ;
/// un code HTTP d'erreur est une réponse, que le cœur interprète.
pub trait Transport: Send + Sync {
    fn envoyer(&self, requete: Requete) -> Result<Reponse, String>;
}

/// Chemin par lequel un appareil a rejoint son entreprise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voie {
    Noeud,
    Boite,
}

/// Ce que l'écran sait et que la synchro doit suivre.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Fil ouvert à l'écran : ses messages et photos arrivent même s'il est clôturé.
    pub canal_affiche: Option<String>,
    /// Réseau non facturé à l'usage (Wi-Fi) : le rattrapage des chantiers clôturés peut s'y faire.
    pub reseau_libre: bool,
}

/// Navigateur qui demande l'accès à la console, lu sur le nœud avant d'accepter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    pub appareil: String,
    pub ip: Option<String>,
    pub age_ms: i64,
}

pub const REFUS_DEJA_UN_NOEUD: &str = "Ton entreprise a déjà un nœud.";

/// Validité de l'invitation « nœud » d'un rattachement par QR : le nœud l'utilise aussitôt.
const RATTACHEMENT_VALIDITE_MS: i64 = 10 * 60_000;

/// Clés de la table `reglages`.
pub mod reglage {
    pub const NOEUD: &str = "noeud";
    pub const BOITE: &str = "boite";
    /// Dernier rang lu sur le nœud, puis dans la boîte.
    pub const RANG: &str = "rang";
    pub const RANG_BOITE: &str = "rang_boite";
    /// Délai de synchro conseillé par la boîte (s), absent si elle n'en donne pas.
    pub const DELAI_BOITE: &str = "delai_boite";
    /// Heure de la dernière synchro réussie (ms).
    pub const DERNIERE_SYNCHRO: &str = "derniere_synchro";
    /// Adhésion interrompue : genèse attendue, à réarmer à l'ouverture.
    pub const ENTREPRISE_ATTENDUE: &str = "entreprise_attendue";
}

/// Échec d'un appel : pas de réponse, redirection, ou code d'erreur.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ErreurHttp {
    Reseau(String),
    Redirection,
    Code(u16, String),
}

impl ErreurHttp {
    fn message(self) -> String {
        match self {
            Self::Reseau(e) => e,
            // Une redirection vient d'un proxy d'authentification devant le nœud :
            // l'appli ne peut pas s'y connecter comme un navigateur.
            Self::Redirection => {
                "Le nœud demande une connexion (proxy) : utilise son adresse locale.".into()
            }
            Self::Code(_, m) => m,
        }
    }
}

/// Message lisible d'une erreur du serveur : son champ « erreur », sinon le code.
fn message_erreur(code: u16, corps: &[u8]) -> String {
    let lisible = serde_json::from_slice::<Value>(corps)
        .ok()
        .and_then(|v| v.get("erreur")?.as_str().map(str::to_string))
        .filter(|m| !m.is_empty());
    match lisible {
        Some(m) => {
            let mut c = m.chars();
            c.next()
                .map(|p| p.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        }
        None => {
            let texte: String = String::from_utf8_lossy(corps).chars().take(200).collect();
            format!("Nœud : erreur {code} {texte}")
                .trim_end()
                .to_string()
        }
    }
}

/// Un serveur (nœud ou boîte), vu par le cœur.
struct Http<'a> {
    base: String,
    t: &'a dyn Transport,
    /// Délai conseillé lu sur la dernière réponse : `None` tant qu'aucune réponse n'est
    /// venue, `Some(None)` si elle n'en portait pas.
    delai: std::cell::Cell<Option<Option<u32>>>,
}

type Entetes = Vec<(String, String)>;

impl<'a> Http<'a> {
    fn new(adresse: &str, t: &'a dyn Transport) -> Self {
        Self {
            base: adresse.trim().trim_end_matches('/').to_string(),
            t,
            delai: std::cell::Cell::new(None),
        }
    }

    fn appel(
        &self,
        methode: &str,
        chemin: &str,
        mut entetes: Entetes,
        corps: Option<(&str, Vec<u8>)>,
        delai_ms: u32,
    ) -> Result<Vec<u8>, ErreurHttp> {
        let corps = corps.map(|(type_, octets)| {
            entetes.push(("content-type".into(), type_.into()));
            octets
        });
        let r = self
            .t
            .envoyer(Requete {
                methode: methode.into(),
                url: format!("{}{chemin}", self.base),
                entetes,
                corps,
                delai_ms,
            })
            .map_err(ErreurHttp::Reseau)?;
        // Lu avant l'interprétation du code : un 429 porte aussi le délai à respecter.
        self.delai.set(Some(
            r.entetes
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(ENTETE_DELAI))
                .and_then(|(_, v)| v.trim().parse::<u32>().ok()),
        ));
        match r.code {
            300..=399 => Err(ErreurHttp::Redirection),
            400.. => Err(ErreurHttp::Code(r.code, message_erreur(r.code, &r.corps))),
            _ => Ok(r.corps),
        }
    }

    fn get(&self, chemin: &str, entetes: Entetes) -> Result<Vec<u8>, ErreurHttp> {
        self.appel("GET", chemin, entetes, None, DELAI_MS)
    }

    fn get_json(&self, chemin: &str, entetes: Entetes) -> Result<Value, String> {
        json_de(&self.get(chemin, entetes).map_err(ErreurHttp::message)?)
    }

    fn post_json(&self, chemin: &str, corps: &Value) -> Result<Value, String> {
        let corps = Some(("application/json", corps.to_string().into_bytes()));
        let rep = self
            .appel("POST", chemin, vec![], corps, DELAI_MS)
            .map_err(ErreurHttp::message)?;
        json_de(&rep)
    }

    fn envoyer_octets(
        &self,
        methode: &str,
        chemin: &str,
        octets: Vec<u8>,
        entetes: Entetes,
    ) -> Result<Vec<u8>, ErreurHttp> {
        let corps = Some(("application/octet-stream", octets));
        self.appel(methode, chemin, entetes, corps, DELAI_MS)
    }
}

fn json_de(octets: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(octets).map_err(|_| "Réponse illisible du serveur.".to_string())
}

fn hash_valide(h: &str) -> bool {
    h.len() == 64
        && h.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Lot d'événements tel que le nœud l'attend : `[{charge, sig}]`.
fn lot(envois: Vec<(String, String)>) -> Value {
    Value::Array(
        envois
            .into_iter()
            .map(|(charge, sig)| json!({ "charge": charge, "sig": sig }))
            .collect(),
    )
}

/// Code d'invitation : 12 caractères sans ambiguïté de lecture, par groupes de 4.
pub fn nouveau_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    // Tirage sans biais : un octet n'est gardé que sous le plus grand multiple de 31.
    let limite = 256 - 256 % ALPHABET.len();
    let mut code = String::with_capacity(14);
    while code.len() < 14 {
        for o in crate::journal::aleatoire::<16>() {
            if code.len() == 14 {
                break;
            }
            if (o as usize) < limite {
                if code.len() == 4 || code.len() == 9 {
                    code.push('-');
                }
                code.push(ALPHABET[o as usize % ALPHABET.len()] as char);
            }
        }
    }
    code
}

/// `code_hash` d'une invitation : SHA-256 du code normalisé en majuscules, comme le cœur.
pub fn empreinte_code(code: &str) -> String {
    sha256_hex(code.trim().to_uppercase().as_bytes())
}

/// Client de la boîte aux lettres (ADR 0006) : dépôt et lecture d'enveloppes chiffrées.
struct Boite<'a> {
    http: Http<'a>,
    id: String,
    jeton: String,
}

/// Lecture d'un fichier dans la boîte.
enum Fichier {
    Present(Vec<u8>),
    /// Pas encore déposé (404) : on réessaiera.
    Absent,
    /// Purgé après sa durée de vie (410, ADR 0015) : inutile de le redemander.
    Expire,
}

impl Boite<'_> {
    fn entetes(&self) -> Entetes {
        vec![("x-pointage-jeton".into(), self.jeton.clone())]
    }

    fn deposer(&self, octets: Vec<u8>) -> Result<(), String> {
        let chemin = format!("/boite/{}", self.id);
        self.http
            .envoyer_octets("POST", &chemin, octets, self.entetes())
            .map(|_| ())
            .map_err(ErreurHttp::message)
    }

    /// Enveloppes de rang supérieur à `depuis`, avec leur rang.
    fn lire(&self, depuis: i64) -> Result<Vec<(i64, Vec<u8>)>, String> {
        let chemin = format!("/boite/{}?depuis={depuis}", self.id);
        let rep = self.http.get_json(&chemin, self.entetes())?;
        let enveloppes = rep["enveloppes"].as_array().cloned().unwrap_or_default();
        enveloppes
            .iter()
            .map(|e| {
                let rang = e["rang"].as_i64().ok_or("rang illisible")?;
                let octets = hex::decode(e["enveloppe"].as_str().unwrap_or(""))
                    .map_err(|_| "enveloppe illisible")?;
                Ok((rang, octets))
            })
            .collect()
    }

    /// Attente longue : dernier rang dès qu'il dépasse `depuis`, ou inchangé après 50 s.
    fn attendre(&self, depuis: i64) -> Result<i64, String> {
        let chemin = format!("/boite/{}/attendre?depuis={depuis}", self.id);
        let rep = self
            .http
            .appel("GET", &chemin, self.entetes(), None, DELAI_ATTENTE_MS)
            .map_err(ErreurHttp::message)?;
        json_de(&rep)?["rang"]
            .as_i64()
            .ok_or_else(|| "Réponse illisible du serveur.".into())
    }

    fn deposer_fichier(&self, nom: &str, enveloppe: Vec<u8>) -> Result<(), String> {
        let chemin = format!("/boite/{}/fichiers/{nom}", self.id);
        self.http
            .envoyer_octets("PUT", &chemin, enveloppe, self.entetes())
            .map(|_| ())
            .map_err(ErreurHttp::message)
    }

    fn lire_fichier(&self, nom: &str) -> Result<Fichier, String> {
        let chemin = format!("/boite/{}/fichiers/{nom}", self.id);
        match self.http.get(&chemin, self.entetes()) {
            Ok(o) => Ok(Fichier::Present(o)),
            Err(ErreurHttp::Code(404, _)) => Ok(Fichier::Absent),
            Err(ErreurHttp::Code(410, _)) => Ok(Fichier::Expire),
            Err(e) => Err(e.message()),
        }
    }
}

/// Échanges réseau d'un appareil.
pub struct Synchro<'a> {
    j: &'a Mutex<Journal>,
    t: &'a dyn Transport,
}

impl<'a> Synchro<'a> {
    pub fn new(j: &'a Mutex<Journal>, t: &'a dyn Transport) -> Self {
        Self { j, t }
    }

    fn j(&self) -> MutexGuard<'a, Journal> {
        self.j.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn auth(&self, quoi: &str) -> Entetes {
        vec![("x-pointage-auth".into(), self.j().entete_auth(quoi))]
    }

    fn regler(&self, cle: &str, valeur: Option<&str>) -> Result<(), String> {
        self.j().regler(cle, valeur)
    }

    /// Synchronise avec le nœud puis avec la boîte, chacun s'il est réglé. Si l'un
    /// échoue, l'autre est quand même tenté, puis la première erreur remonte.
    pub fn lancer(&self, o: &Options) -> Result<(), String> {
        let noeud = self.via_noeud(o);
        let boite = self.via_boite(o);
        noeud?;
        boite?;
        let j = self.j();
        if j.reglage(reglage::NOEUD)?.is_some() || j.reglage(reglage::BOITE)?.is_some() {
            j.regler(reglage::DERNIERE_SYNCHRO, Some(&now_ms().to_string()))?;
        }
        Ok(())
    }

    // ---------- nœud ----------

    fn noeud(&self) -> Result<Option<Http<'a>>, String> {
        Ok(self
            .j()
            .reglage(reglage::NOEUD)?
            .map(|a| Http::new(&a, self.t)))
    }

    /// Envoie mes événements non confirmés, reçoit la suite, comble les maillons,
    /// donne au nœud les photos qui lui manquent et télécharge celles qui me manquent.
    fn via_noeud(&self, o: &Options) -> Result<(), String> {
        let Some(http) = self.noeud()? else {
            return Ok(());
        };
        let envoi = self.j().a_envoyer()?;
        if !envoi.is_empty() {
            let rep = http.post_json("/api/evenements", &lot(envoi))?;
            self.confirmer(&rep)?;
            if let Some(rejet) = rep["rejet"].as_str() {
                return Err(format!("Refusé par le nœud : {rejet}"));
            }
        }
        self.recevoir(&http)?;
        self.rattraper(&http, o)?;
        self.donner_manquants(&http);
        self.telecharger_photos(&http, o);
        Ok(())
    }

    fn confirmer(&self, rep: &Value) -> Result<(), String> {
        let j = self.j();
        for a in rep["acquis"].as_array().into_iter().flatten() {
            if let Some(h) = a["hash"].as_str() {
                j.confirmer(h)?;
            }
        }
        Ok(())
    }

    /// Lit la suite du journal ; les messages des chantiers clôturés arrivent en maillons (ADR 0012).
    fn recevoir(&self, http: &Http) -> Result<(), String> {
        let depuis = self.j().reglage_nombre(reglage::RANG)?;
        let auth = self.auth("GET /api/evenements");
        let chemin = format!("/api/evenements?depuis={depuis}&differer=1");
        let rep = http.get_json(&chemin, auth)?;
        let evs = rep["evenements"].as_array().cloned().unwrap_or_default();
        let Some(rang) = evs.iter().filter_map(|e| e["rang"].as_i64()).max() else {
            return Ok(());
        };
        let mut j = self.j();
        j.recevoir_lot(&evs)?;
        j.regler(reglage::RANG, Some(&rang.to_string()))
    }

    /// Comble les maillons : le fil affiché tout de suite, sinon un chantier par synchro
    /// en Wi-Fi, pour que l'historique finisse complet.
    fn rattraper(&self, http: &Http, o: &Options) -> Result<(), String> {
        let attente = self.j().canaux_en_attente()?;
        let affiche = o.canal_affiche.as_ref().filter(|c| attente.contains(c));
        let canal = match affiche {
            Some(c) => c.clone(),
            None if o.reseau_libre => match attente.first() {
                Some(c) => c.clone(),
                None => return Ok(()),
            },
            None => return Ok(()),
        };
        let chemin = format!("/api/evenements/canal/{canal}");
        let rep = http.get_json(&chemin, self.auth(&format!("GET {chemin}")))?;
        let evs = rep["evenements"].as_array().cloned().unwrap_or_default();
        self.j().recevoir_lot(&evs).map(|_| ())
    }

    /// Le nœud dit quelles photos citées par le journal il n'a pas ; je dépose celles
    /// que j'ai, quel qu'en soit l'auteur (ADR 0011). Un nœud plus ancien ne connaît pas
    /// la route, une photo refusée ne bloque pas les autres : rien n'est une erreur ici.
    fn donner_manquants(&self, http: &Http) {
        let chemin = "/api/fichiers/manquants";
        let Ok(rep) = http.get_json(chemin, self.auth(&format!("GET {chemin}"))) else {
            return;
        };
        let dossier = self.j().dossier_fichiers();
        for h in rep["manquants"].as_array().into_iter().flatten() {
            let Some(h) = h.as_str().filter(|h| hash_valide(h)) else {
                continue;
            };
            let Ok(octets) = std::fs::read(dossier.join(h)) else {
                continue;
            };
            let put = format!("/api/fichiers/{h}");
            let _ = http.envoyer_octets("PUT", &put, octets, self.auth(&format!("PUT {put}")));
        }
    }

    /// Télécharge les photos attendues et absentes ; une photo introuvable ne bloque pas les autres.
    fn telecharger_photos(&self, http: &Http, o: &Options) {
        for h in self.photos_manquantes(o) {
            let chemin = format!("/api/fichiers/{h}");
            if let Ok(octets) = http.get(&chemin, self.auth(&format!("GET {chemin}"))) {
                // Le nom est le SHA-256 du contenu : on ne range rien d'autre.
                if sha256_hex(&octets) == h {
                    let _ = self.ranger_photo(&h, &octets);
                }
            }
        }
    }

    /// Range une photo sous son hash, par un fichier temporaire : jamais de photo à moitié écrite.
    fn ranger_photo(&self, hash: &str, octets: &[u8]) -> std::io::Result<()> {
        let dossier = self.j().dossier_fichiers();
        std::fs::create_dir_all(&dossier)?;
        let tmp = dossier.join(format!("{hash}.tmp"));
        std::fs::write(&tmp, octets)?;
        std::fs::rename(tmp, dossier.join(hash))
    }

    /// Événements `message.photo` du journal, dans l'ordre.
    fn photos(&self) -> Result<Vec<Value>, String> {
        let evs = self.j().evenements()?;
        Ok(evs
            .into_iter()
            .filter(|e| e["type"] == "message.photo")
            .collect())
    }

    /// Photos à télécharger d'office, absentes de l'appareil : celles des chantiers ouverts
    /// et du fil affiché. Celles d'un chantier clôturé attendent qu'on l'ouvre, pour qu'un
    /// nouvel inscrit ne charge pas tout l'historique (ADR 0011).
    fn photos_manquantes(&self, o: &Options) -> Vec<String> {
        let (evs, dossier) = {
            let j = self.j();
            (j.evenements().unwrap_or_default(), j.dossier_fichiers())
        };
        let mut clos = std::collections::HashSet::new();
        for e in &evs {
            let canal = e["corps"]["canal"].as_str().unwrap_or("");
            match e["type"].as_str() {
                Some("canal.cloture") => clos.insert(canal),
                Some("canal.reouverture") => clos.remove(canal),
                _ => false,
            };
        }
        let affiche = o.canal_affiche.as_deref();
        evs.iter()
            .filter(|e| e["type"] == "message.photo")
            .filter(|e| {
                let c = e["corps"]["canal"].as_str().unwrap_or("");
                !clos.contains(c) || Some(c) == affiche
            })
            .filter_map(|e| e["corps"]["fichier"].as_str())
            .filter(|h| hash_valide(h) && !dossier.join(h).exists())
            .map(str::to_string)
            .collect()
    }

    // ---------- boîte ----------

    fn boite(&self) -> Result<Option<Boite<'a>>, String> {
        let j = self.j();
        let (Some(adresse), Some(cle)) = (j.reglage(reglage::BOITE)?, j.cle_adresse()?) else {
            return Ok(None);
        };
        Ok(Some(Boite {
            http: Http::new(&adresse, self.t),
            id: boite::id_boite(&cle),
            jeton: boite::jeton_boite(&cle),
        }))
    }

    /// Dépose mes photos puis mes événements pas encore déposés, lit la suite depuis le
    /// dernier rang, puis télécharge les photos attendues.
    fn via_boite(&self, o: &Options) -> Result<(), String> {
        let Some(b) = self.boite()? else {
            return Ok(());
        };
        let r = self.echanger_boite(&b, o);
        self.noter_delai(&b)?;
        r
    }

    /// Retient le délai de synchro que la boîte vient de conseiller (ADR 0023), ou l'oublie
    /// si sa réponse n'en portait pas. Sans réponse du tout, l'ancien délai reste.
    fn noter_delai(&self, b: &Boite) -> Result<(), String> {
        match b.http.delai.get() {
            Some(d) => self.regler(reglage::DELAI_BOITE, d.map(|d| d.to_string()).as_deref()),
            None => Ok(()),
        }
    }

    /// Délai (s) que la boîte demande avant la prochaine synchro. `None` : boîte sans
    /// délai (Docker, attente longue). Sert aussi à savoir que la boîte ne réveille pas.
    pub fn delai_boite(&self) -> Result<Option<u32>, String> {
        Ok(self
            .j()
            .reglage(reglage::DELAI_BOITE)?
            .and_then(|v| v.parse().ok()))
    }

    fn echanger_boite(&self, b: &Boite, o: &Options) -> Result<(), String> {
        // Les photos d'abord, pour qu'elles soient là quand l'événement arrive.
        self.deposer_photos_boite(b)?;
        let a_deposer = self.j().a_deposer()?;
        for (hash, octets) in a_deposer {
            b.deposer(octets)?;
            self.j().marquer_depose(&hash)?;
        }
        // Par pages : la boîte rend au plus 500 enveloppes à la fois.
        loop {
            let page = b.lire(self.j().reglage_nombre(reglage::RANG_BOITE)?)?;
            let Some(rang) = page.iter().map(|(r, _)| *r).max() else {
                break;
            };
            let mut j = self.j();
            for (_, octets) in &page {
                let _: Reception = j.recevoir_enveloppe(octets)?;
            }
            j.reessayer_en_attente()?;
            j.regler(reglage::RANG_BOITE, Some(&rang.to_string()))?;
        }
        self.telecharger_photos_boite(b, o)
    }

    /// Dépose dans la boîte mes photos pas encore déposées. Même avec un nœud : un
    /// collègue qui a rejoint par lien ne connaît que la boîte (ADR 0015).
    fn deposer_photos_boite(&self, b: &Boite) -> Result<(), String> {
        let moi = self.j().cle_publique();
        let dossier = self.j().dossier_fichiers();
        for e in self.photos()? {
            let Some(h) = e["corps"]["fichier"].as_str().filter(|h| hash_valide(h)) else {
                continue;
            };
            if e["auteur"] != moi.as_str()
                || self.j().photo_listee(ListePhotos::DeposeesBoite, h)?
            {
                continue;
            }
            let Ok(octets) = std::fs::read(dossier.join(h)) else {
                continue;
            };
            let (nom, enveloppe) = self.j().fichier_pour_boite(h, &octets)?;
            b.deposer_fichier(&nom, enveloppe)?;
            self.j().lister_photo(ListePhotos::DeposeesBoite, h)?;
        }
        Ok(())
    }

    /// Télécharge les photos attendues et absentes ; 404 ou fichier invalide : on
    /// réessaiera plus tard. Expirée (410) : retenue pour ne plus la demander à la boîte ;
    /// le nœud reste une source.
    fn telecharger_photos_boite(&self, b: &Boite, o: &Options) -> Result<(), String> {
        for h in self.photos_manquantes(o) {
            if self.j().photo_listee(ListePhotos::ExpireesBoite, &h)? {
                continue;
            }
            let nom = self.j().nom_fichier_boite(&h)?;
            match b.lire_fichier(&nom)? {
                Fichier::Absent => {}
                Fichier::Expire => self.j().lister_photo(ListePhotos::ExpireesBoite, &h)?,
                // L'ouverture vérifie le chiffrement et le SHA-256 du clair.
                Fichier::Present(enveloppe) => {
                    let ouvert = self.j().recevoir_fichier_boite(&h, &enveloppe);
                    if let Ok(octets) = ouvert {
                        let _ = self.ranger_photo(&h, &octets);
                    }
                }
            }
        }
        Ok(())
    }

    /// Attente longue sur la boîte : vrai s'il y a du nouveau à synchroniser. Une boîte à
    /// délai (ADR 0023) répond tout de suite : l'appelant doit alors attendre `delai_boite`.
    pub fn attendre_boite(&self) -> Result<bool, String> {
        let b = self.boite()?.ok_or("Aucune boîte réglée.")?;
        let depuis = self.j().reglage_nombre(reglage::RANG_BOITE)?;
        let r = b.attendre(depuis);
        self.noter_delai(&b)?;
        Ok(r? > depuis)
    }

    /// Clé publique VAPID de la boîte (base64url), pour s'abonner aux réveils.
    pub fn cle_vapid(&self) -> Result<String, String> {
        let b = self.boite()?.ok_or("Aucune boîte réglée.")?;
        b.http.get_json("/boite/vapid", vec![])?["cle"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "Réponse illisible du serveur.".into())
    }

    /// Abonne ce téléphone aux réveils : destination du distributeur et clés de chiffrement.
    pub fn abonner(&self, endpoint: &str, p256dh: &str, auth: &str) -> Result<(), String> {
        let b = self.boite()?.ok_or("Aucune boîte réglée.")?;
        let corps = json!({ "endpoint": endpoint, "p256dh": p256dh, "auth": auth });
        let chemin = format!("/boite/{}/abonnements", b.id);
        b.http
            .envoyer_octets("POST", &chemin, corps.to_string().into_bytes(), b.entetes())
            .map(|_| ())
            .map_err(ErreurHttp::message)
    }

    // ---------- rejoindre ----------

    /// Rejoint une entreprise par un lien d'invitation. `adresse` remplace l'hôte du
    /// lien quand elle est renseignée (nœud joint par son adresse locale).
    pub fn rejoindre(&self, lien: &str, adresse: &str, prenom: &str) -> Result<Voie, String> {
        let inv = lire_invitation(lien);
        let base = match adresse.trim() {
            "" => inv.noeud.clone().unwrap_or_default(),
            a => a.to_string(),
        };
        let base = base.trim_end_matches('/');
        if base.is_empty() {
            return Err("Adresse requise.".into());
        }
        if inv.code.trim().is_empty() {
            return Err("Code d'invitation requis.".into());
        }
        // Lien d'une époque > 0 (ADR 0014) : clé d'adresse et clé courante.
        match (&inv.cle, &inv.cle_adresse) {
            (Some(c), Some(a)) if inv.epoque > 0 => self.j().adopter_cles(a, inv.epoque, c)?,
            (Some(c), _) => self.j().adopter_cle(c)?,
            _ => {}
        }
        if inv.boite {
            let id = inv
                .entreprise
                .as_deref()
                .ok_or("Lien d'invitation incomplet.")?;
            if inv.cle.is_none() {
                return Err("Ce lien ne contient pas la clé de l'entreprise.".into());
            }
            self.rejoindre_par_boite(id, base, &inv.code, prenom)?;
            return Ok(Voie::Boite);
        }
        self.rejoindre_par_noeud(inv.entreprise.as_deref(), base, &inv.code, prenom)?;
        Ok(Voie::Noeud)
    }

    /// Adhésion signée envoyée au nœud, puis réception de l'historique (ADR 0005).
    fn rejoindre_par_noeud(
        &self,
        entreprise: Option<&str>,
        base: &str,
        code: &str,
        prenom: &str,
    ) -> Result<(), String> {
        let http = Http::new(base, self.t);
        let id = match entreprise {
            Some(id) => id.to_string(),
            None => http.get_json("/api/info", vec![])?["id_entreprise"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or("Ce nœud n'a pas encore d'entreprise.")?
                .to_string(),
        };
        let adhesion = self.j().preparer_adhesion(code, prenom)?;
        let rep = http.post_json("/api/evenements", &lot(vec![adhesion]))?;
        if let Some(rejet) = rep["rejet"].as_str() {
            return Err(rejet.to_string());
        }
        self.attendre_entreprise(&id)?;
        self.regler(reglage::NOEUD, Some(base))?;
        self.recevoir(&http)?;
        self.regler(reglage::ENTREPRISE_ATTENDUE, None)
    }

    /// Sans nœud (ADR 0006) : la clé du lien ouvre la boîte, l'historique en vient,
    /// puis l'adhésion signée y est déposée.
    fn rejoindre_par_boite(
        &self,
        id: &str,
        base: &str,
        code: &str,
        prenom: &str,
    ) -> Result<(), String> {
        self.attendre_entreprise(id)?;
        self.regler(reglage::BOITE, Some(base))?;
        self.via_boite(&Options::default())?;
        self.j().adherer(code, prenom)?;
        self.via_boite(&Options::default())?;
        self.regler(reglage::ENTREPRISE_ATTENDUE, None)
    }

    /// Genèse attendue, gardée dans les réglages : une adhésion interrompue reprend à l'ouverture.
    fn attendre_entreprise(&self, id: &str) -> Result<(), String> {
        let mut j = self.j();
        j.attendre_entreprise(id)?;
        j.regler(reglage::ENTREPRISE_ATTENDUE, Some(id))
    }

    // ---------- console et rattachement ----------

    /// Nœud de l'entreprise, à condition que le QR scanné vienne bien de lui.
    fn noeud_du_defi(&self, defi: &DefiConsole) -> Result<Http<'a>, String> {
        let http = self
            .noeud()?
            .ok_or("Aucun nœud réglé : la console est servie par le nœud.")?;
        let vient_du_noeud = self
            .j()
            .membres()?
            .iter()
            .any(|(cle, _, role, _)| role == "noeud" && cle.starts_with(&defi.debut_cle));
        if !vient_du_noeud {
            return Err("Ce code ne vient pas du nœud de ton entreprise.".into());
        }
        Ok(http)
    }

    /// Qui demande l'accès à la console (navigateur, âge, adresse si connue), avant d'accepter.
    pub fn provenance(&self, defi: &DefiConsole) -> Result<Provenance, String> {
        let http = self.noeud_du_defi(defi)?;
        let chemin = format!("/api/console/defi/{}", defi.defi);
        let p = http.get_json(&chemin, self.auth(&format!("GET {chemin}")))?;
        Ok(Provenance {
            appareil: p["appareil"]
                .as_str()
                .unwrap_or("Navigateur inconnu")
                .to_string(),
            ip: p["ip"]
                .as_str()
                .filter(|ip| !ip.trim().is_empty())
                .map(str::to_string),
            age_ms: p["age_ms"].as_i64().unwrap_or(0),
        })
    }

    /// Console du nœud (ADR 0009) : signe le défi scanné sur l'ordinateur et l'envoie
    /// à notre propre nœud.
    pub fn accepter_defi(&self, defi: &DefiConsole) -> Result<(), String> {
        let http = self.noeud_du_defi(defi)?;
        let chemin = format!("/api/console/defi/{}/accepter", defi.defi);
        let auth = self.auth(&format!("POST {chemin}"));
        http.envoyer_octets("POST", &chemin, vec![], auth)
            .map(|_| ())
            .map_err(ErreurHttp::message)
    }

    /// Rattache un nœud vierge par QR (ADR 0010) : crée une invitation « noeud », remet
    /// au nœud tout le journal avec le code, puis règle son adresse.
    pub fn rattacher(&self, r: &Rattachement) -> Result<(), String> {
        // Un faux QR ne doit pas pouvoir détourner une entreprise qui a déjà son nœud :
        // remplacer un nœud passe par sa sauvegarde ou par POINTAGE_INVITATION.
        if self.j().membres()?.iter().any(|m| m.2 == "noeud") {
            return Err(REFUS_DEJA_UN_NOEUD.into());
        }
        let code = nouveau_code();
        let corps = json!({
            "code_hash": empreinte_code(&code),
            "role": "noeud",
            "expire": now_ms() + RATTACHEMENT_VALIDITE_MS,
        });
        let journal = {
            let mut j = self.j();
            j.emettre("invitation", corps)?;
            j.journal_complet()?
        };
        let envoi = json!({ "code": code, "code_noeud": r.code, "lot": lot(journal) });
        let rep = Http::new(&r.origine, self.t).post_json("/api/rattacher", &envoi)?;
        self.confirmer(&rep)?;
        self.regler(reglage::NOEUD, Some(r.origine.trim_end_matches('/')))
    }
}

/// Adresse saisie dans les Paramètres : sans espaces ni `/` final ; vide l'efface.
pub fn regler_adresse(j: &Journal, cle: &str, adresse: &str) -> Result<Option<String>, String> {
    let a = adresse.trim().trim_end_matches('/');
    let a = (!a.is_empty()).then(|| a.to_string());
    j.regler(cle, a.as_deref())?;
    Ok(a)
}

#[cfg(test)]
mod tests;
