//! Banc de synchro : un faux réseau qui sert un nœud (journal du cœur) et une
//! boîte (boîte du cœur), pour éprouver toute la logique sans serveur HTTP.

use super::*;
use crate::boite::{Boite as Serveur, ErreurBoite};
use crate::journal::tests::journal_vierge;
use crate::liens::{en_base64url, lire_rattachement};
use std::collections::HashMap;

const NOEUD: &str = "https://noeud.exemple.fr";
const BOITE: &str = "https://boite.exemple.fr";

struct Banc {
    noeud: Mutex<Journal>,
    photos_noeud: Mutex<HashMap<String, Vec<u8>>>,
    boite: Serveur,
    /// Requêtes reçues, « MÉTHODE url », pour vérifier ce qui part.
    journal: Mutex<Vec<String>>,
    /// Code forcé pour toute réponse (panne, proxy).
    force: Mutex<Option<u16>>,
    /// Délai que la boîte annonce (ADR 0023), comme une boîte sur Worker : `x-pointage-delai`
    /// sur chaque réponse. Sans valeur, elle se comporte comme la boîte Docker.
    delai_boite: Mutex<Option<u32>>,
    /// Code forcé pour les seules réponses de la boîte (429 d'une boîte au budget épuisé).
    force_boite: Mutex<Option<u16>>,
}

fn rep(code: u16, corps: Value) -> Result<Reponse, String> {
    Ok(Reponse {
        code,
        corps: corps.to_string().into_bytes(),
        entetes: vec![],
    })
}

fn octets(code: u16, corps: Vec<u8>) -> Result<Reponse, String> {
    Ok(Reponse {
        code,
        corps,
        entetes: vec![],
    })
}

impl Banc {
    fn new() -> Self {
        let (noeud, _) = journal_vierge();
        let d = std::env::temp_dir().join(format!(
            "pointage-banc-{}",
            hex::encode(crate::journal::aleatoire::<6>())
        ));
        std::fs::create_dir_all(&d).unwrap();
        Self {
            noeud: Mutex::new(noeud),
            photos_noeud: Mutex::new(HashMap::new()),
            boite: Serveur::ouvrir(&d.join("boite.sqlite")).unwrap(),
            journal: Mutex::new(vec![]),
            force: Mutex::new(None),
            delai_boite: Mutex::new(None),
            force_boite: Mutex::new(None),
        }
    }

    fn requetes(&self, debut: &str) -> usize {
        self.journal
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.starts_with(debut))
            .count()
    }

    fn noeud(&self, r: &Requete, chemin: &str, query: &str) -> Result<Reponse, String> {
        let mut n = self.noeud.lock().unwrap();
        let auth = r
            .entetes
            .iter()
            .find(|(k, _)| k == "x-pointage-auth")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let corps: Value = r
            .corps
            .as_ref()
            .and_then(|c| serde_json::from_slice(c).ok())
            .unwrap_or(Value::Null);
        let envois = |v: &Value| -> Vec<(String, String)> {
            v.as_array()
                .into_iter()
                .flatten()
                .map(|e| {
                    (
                        e["charge"].as_str().unwrap().into(),
                        e["sig"].as_str().unwrap().into(),
                    )
                })
                .collect()
        };
        match (r.methode.as_str(), chemin) {
            ("GET", "/api/info") => rep(200, json!({ "id_entreprise": n.id_entreprise()? })),
            ("POST", "/api/rattacher") => {
                let acquis = n.adopter(&envois(&corps["lot"]), corps["code"].as_str().unwrap())?;
                rep(200, json!({ "acquis": acquis }))
            }
            ("POST", "/api/evenements") => {
                let mut acquis = vec![];
                for (c, s) in envois(&corps) {
                    match n.ajouter(&c, &s) {
                        Ok(a) => acquis.push(a),
                        Err(x) => return rep(200, json!({ "acquis": acquis, "rejet": x })),
                    }
                }
                rep(200, json!({ "acquis": acquis }))
            }
            ("GET", "/api/evenements") => {
                if n.authentifier(&auth, "GET /api/evenements").is_err() {
                    return rep(401, json!({ "erreur": "authentification refusée" }));
                }
                let depuis = query
                    .split('&')
                    .find_map(|p| p.strip_prefix("depuis="))
                    .unwrap();
                rep(
                    200,
                    json!({ "evenements": n.lire_depuis_differe(depuis.parse().unwrap())? }),
                )
            }
            ("GET", "/api/fichiers/manquants") => {
                let photos = self.photos_noeud.lock().unwrap();
                let manquants: Vec<String> = n
                    .lire_depuis(0)?
                    .iter()
                    .filter_map(|e| serde_json::from_str::<Value>(e["charge"].as_str()?).ok())
                    .filter(|c| c["type"] == "message.photo")
                    .filter_map(|c| c["corps"]["fichier"].as_str().map(str::to_string))
                    .filter(|h| !photos.contains_key(h))
                    .collect();
                rep(200, json!({ "manquants": manquants }))
            }
            (m, c) if c.starts_with("/api/fichiers/") => {
                let h = &c["/api/fichiers/".len()..];
                let mut photos = self.photos_noeud.lock().unwrap();
                match m {
                    "PUT" => {
                        photos.insert(h.into(), r.corps.clone().unwrap());
                        octets(200, vec![])
                    }
                    _ => match photos.get(h) {
                        Some(o) => octets(200, o.clone()),
                        None => rep(404, json!({ "erreur": "fichier inconnu" })),
                    },
                }
            }
            (m, c) if c.starts_with("/api/console/defi/") => {
                let quoi = format!("{m} {c}");
                if n.authentifier(&auth, &quoi).is_err() {
                    return rep(401, json!({ "erreur": "authentification refusée" }));
                }
                rep(
                    200,
                    json!({ "appareil": "Firefox sur Linux", "ip": null, "age_ms": 1200 }),
                )
            }
            _ => rep(404, json!({ "erreur": "route inconnue" })),
        }
    }

    fn boite(&self, r: &Requete, chemin: &str, query: &str) -> Result<Reponse, String> {
        let jeton = r
            .entetes
            .iter()
            .find(|(k, _)| k == "x-pointage-jeton")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let b = &self.boite;
        let erreur = |e: ErreurBoite| {
            let code = if e == ErreurBoite::FichierExpire {
                410
            } else {
                400
            };
            rep(code, json!({ "erreur": e.message() }))
        };
        if chemin == "/boite/vapid" {
            return rep(200, json!({ "cle": "CLE-VAPID" }));
        }
        let parties: Vec<&str> = chemin.trim_start_matches("/boite/").split('/').collect();
        let id = parties[0];
        let depuis = || -> i64 { query.strip_prefix("depuis=").unwrap().parse().unwrap() };
        let res = match (r.methode.as_str(), &parties[1..]) {
            ("POST", []) => b
                .deposer(id, &jeton, r.corps.as_ref().unwrap())
                .map(|_| json!({})),
            ("GET", []) => b.lire(id, &jeton, depuis()).map(|l| {
                let e: Vec<Value> = l
                    .iter()
                    .map(|(rang, o)| json!({ "rang": rang, "enveloppe": hex::encode(o) }))
                    .collect();
                json!({ "enveloppes": e })
            }),
            ("GET", ["attendre"]) => b
                .dernier_rang(id, &jeton)
                .map(|rang| json!({ "rang": rang })),
            ("POST", ["abonnements"]) => Ok(json!({})),
            ("PUT", ["fichiers", nom]) => b
                .deposer_fichier(id, &jeton, nom, r.corps.as_ref().unwrap())
                .map(|_| json!({})),
            ("GET", ["fichiers", nom]) => {
                return match b.lire_fichier(id, &jeton, nom) {
                    Ok(Some(o)) => octets(200, o),
                    Ok(None) => rep(404, json!({ "erreur": "fichier inconnu" })),
                    Err(e) => erreur(e),
                };
            }
            _ => return rep(404, json!({ "erreur": "route inconnue" })),
        };
        match res {
            Ok(v) => rep(200, v),
            Err(e) => erreur(e),
        }
    }
}

impl Transport for Banc {
    fn envoyer(&self, r: Requete) -> Result<Reponse, String> {
        self.journal
            .lock()
            .unwrap()
            .push(format!("{} {}", r.methode, r.url));
        if let Some(code) = *self.force.lock().unwrap() {
            return match code {
                0 => Err("Pas de réseau".into()),
                c => octets(c, b"<html>".to_vec()),
            };
        }
        let (base, reste) = r.url.split_at(r.url.find(".fr").unwrap() + 3);
        let (chemin, query) = reste.split_once('?').unwrap_or((reste, ""));
        match base {
            NOEUD => self.noeud(&r, chemin, query),
            BOITE => {
                let mut rep = match *self.force_boite.lock().unwrap() {
                    Some(c) => rep(c, json!({ "erreur": "trop de requêtes" })),
                    None => self.boite(&r, chemin, query),
                }?;
                if let Some(d) = *self.delai_boite.lock().unwrap() {
                    rep.entetes.push(("x-pointage-delai".into(), d.to_string()));
                }
                Ok(rep)
            }
            _ => Err("hôte inconnu".into()),
        }
    }
}

/// Un téléphone : son journal, sa synchro sur le banc.
struct Tel {
    j: Mutex<Journal>,
    d: std::path::PathBuf,
}

impl Tel {
    fn new() -> Self {
        let (j, d) = journal_vierge();
        Self {
            j: Mutex::new(j),
            d,
        }
    }

    fn s<'a>(&'a self, banc: &'a Banc) -> Synchro<'a> {
        Synchro::new(&self.j, banc)
    }

    fn regler(&self, cle: &str, v: &str) {
        regler_adresse(&self.j.lock().unwrap(), cle, v).unwrap();
    }

    fn emettre(&self, type_: &str, corps: Value) -> String {
        self.j.lock().unwrap().emettre(type_, corps).unwrap()
    }

    /// Range une photo comme l'appli (sous son hash) et l'annonce dans le chantier.
    fn photo(&self, canal: &str, contenu: &[u8]) -> String {
        let h = sha256_hex(contenu);
        let dossier = self.d.join("fichiers");
        std::fs::create_dir_all(&dossier).unwrap();
        std::fs::write(dossier.join(&h), contenu).unwrap();
        self.emettre(
            "message.photo",
            json!({ "canal": canal, "fichier": h, "taille": contenu.len(), "apercu": "Photo" }),
        );
        h
    }

    fn a_la_photo(&self, h: &str) -> bool {
        self.d.join("fichiers").join(h).exists()
    }

    fn noms(&self) -> Vec<String> {
        self.j
            .lock()
            .unwrap()
            .membres()
            .unwrap()
            .into_iter()
            .map(|m| m.1)
            .collect()
    }

    /// Invitation de technicien émise par ce téléphone ; renvoie le code.
    fn inviter(&self, code: &str) {
        self.emettre(
            "invitation",
            json!({ "code_hash": empreinte_code(code), "role": "technicien", "expire": now_ms() + 3_600_000 }),
        );
    }

    fn id(&self) -> String {
        self.j.lock().unwrap().id_entreprise().unwrap().unwrap()
    }

    fn cle(&self) -> String {
        en_base64url(&self.j.lock().unwrap().cle_entreprise().unwrap().unwrap())
    }
}

fn alice_et_son_chantier() -> (Tel, String) {
    let alice = Tel::new();
    alice
        .j
        .lock()
        .unwrap()
        .creer_entreprise("Mon entreprise", "Alice")
        .unwrap();
    let canal = alice.emettre("canal.creation", json!({ "client": "Client" }));
    (alice, canal)
}

#[test]
fn deux_telephones_par_la_boite_seule() {
    let banc = Banc::new();
    let (alice, canal) = alice_et_son_chantier();
    alice.regler(reglage::BOITE, &format!("{BOITE}/"));
    let photo = alice.photo(&canal, b"une photo");
    alice.inviter("TECH-0001");
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert!(
        alice
            .j
            .lock()
            .unwrap()
            .reglage(reglage::DERNIERE_SYNCHRO)
            .unwrap()
            .is_some()
    );

    let bob = Tel::new();
    let lien = format!(
        "{BOITE}/#rejoindre=TECH-0001&e={}&k={}&b=1&v=2",
        alice.id(),
        alice.cle()
    );
    assert_eq!(
        bob.s(&banc).rejoindre(&lien, "", "Bob").unwrap(),
        Voie::Boite
    );
    assert_eq!(
        bob.j
            .lock()
            .unwrap()
            .reglage(reglage::BOITE)
            .unwrap()
            .as_deref(),
        Some(BOITE)
    );
    assert_eq!(
        bob.j
            .lock()
            .unwrap()
            .reglage(reglage::ENTREPRISE_ATTENDUE)
            .unwrap(),
        None
    );
    assert!(
        bob.a_la_photo(&photo),
        "photo du chantier ouvert téléchargée et déchiffrée"
    );

    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert!(
        alice.noms().contains(&"Bob".to_string()),
        "adhésion de Bob reçue par la boîte"
    );
    // Rien de neuf : l'attente longue le dit, et une synchro de plus ne redépose rien.
    assert!(!alice.s(&banc).attendre_boite().unwrap());
    let depots = banc.requetes("POST https://boite");
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert_eq!(banc.requetes("POST https://boite"), depots);
    assert_eq!(
        banc.requetes("PUT https://boite"),
        1,
        "photo déposée une fois"
    );
}

#[test]
fn photo_expiree_dans_la_boite_n_est_plus_demandee() {
    let banc = Banc::new();
    let (alice, canal) = alice_et_son_chantier();
    alice.regler(reglage::BOITE, BOITE);
    let photo = alice.photo(&canal, b"vieille photo");
    alice.inviter("TECH-0001");
    alice.s(&banc).lancer(&Options::default()).unwrap();
    banc.boite.purger_fichiers(now_ms() + 1).unwrap();

    let bob = Tel::new();
    let lien = format!(
        "{BOITE}/#rejoindre=TECH-0001&e={}&k={}&b=1&v=2",
        alice.id(),
        alice.cle()
    );
    bob.s(&banc).rejoindre(&lien, "", "Bob").unwrap();
    assert!(!bob.a_la_photo(&photo));
    assert!(
        bob.j
            .lock()
            .unwrap()
            .photo_listee(ListePhotos::ExpireesBoite, &photo)
            .unwrap()
    );
    let lectures = banc.requetes("GET https://boite.exemple.fr/boite/");
    bob.s(&banc).lancer(&Options::default()).unwrap();
    let fichiers = |b: &Banc| {
        b.journal
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.contains("/fichiers/"))
            .count()
    };
    assert_eq!(
        banc.requetes("GET https://boite.exemple.fr/boite/"),
        lectures + 1,
        "une lecture d'enveloppes, pas de photo"
    );
    assert_eq!(fichiers(&banc), 2, "un dépôt, une lecture expirée");
}

#[test]
fn rattachement_puis_adhesion_par_le_noeud() {
    let banc = Banc::new();
    let (alice, canal) = alice_et_son_chantier();
    let photo = alice.photo(&canal, b"photo par le noeud");
    let qr = lire_rattachement(&format!("pointage-noeud:2:AB2C3D:{NOEUD}")).unwrap();
    alice.s(&banc).rattacher(&qr).unwrap();
    assert_eq!(
        alice
            .j
            .lock()
            .unwrap()
            .reglage(reglage::NOEUD)
            .unwrap()
            .as_deref(),
        Some(NOEUD)
    );
    assert!(
        alice.j.lock().unwrap().a_envoyer().unwrap().is_empty(),
        "tout le journal confirmé"
    );

    alice.inviter("TECH-0002");
    alice.s(&banc).lancer(&Options::default()).unwrap();
    // Le nœud est maintenant membre : un second QR est refusé sans rien envoyer.
    let appels = banc.requetes("POST https://noeud.exemple.fr/api/rattacher");
    assert_eq!(
        alice.s(&banc).rattacher(&qr),
        Err(REFUS_DEJA_UN_NOEUD.into())
    );
    assert_eq!(
        banc.requetes("POST https://noeud.exemple.fr/api/rattacher"),
        appels
    );
    assert!(
        banc.photos_noeud.lock().unwrap().contains_key(&photo),
        "photo donnée au nœud qui la réclame"
    );

    let bob = Tel::new();
    // Lien sans identifiant d'entreprise : demandé au nœud ; adresse saisie à la place de l'hôte.
    let voie = bob
        .s(&banc)
        .rejoindre(
            "https://autre.exemple.fr/#rejoindre=tech-0002",
            NOEUD,
            "Bob",
        )
        .unwrap();
    assert_eq!(voie, Voie::Noeud);
    assert!(bob.noms().contains(&"Alice".to_string()));
    bob.s(&banc).lancer(&Options::default()).unwrap();
    assert!(bob.a_la_photo(&photo));
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert!(alice.noms().contains(&"Bob".to_string()));
}

#[test]
fn console_seulement_pour_le_noeud_de_l_entreprise() {
    let banc = Banc::new();
    let (alice, _) = alice_et_son_chantier();
    let defi = |debut: &str| DefiConsole {
        debut_cle: debut.into(),
        defi: "fedcba9876543210".into(),
    };
    assert!(
        alice
            .s(&banc)
            .provenance(&defi("0123456789abcdef"))
            .unwrap_err()
            .contains("Aucun nœud")
    );
    let qr = lire_rattachement(&format!("pointage-noeud:2:AB2C3D:{NOEUD}")).unwrap();
    alice.s(&banc).rattacher(&qr).unwrap();
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert!(
        alice
            .s(&banc)
            .accepter_defi(&defi("0123456789abcdef"))
            .unwrap_err()
            .contains("ne vient pas")
    );
    let cle_noeud = banc.noeud.lock().unwrap().cle_publique();
    let p = alice.s(&banc).provenance(&defi(&cle_noeud[..16])).unwrap();
    assert_eq!(
        p,
        Provenance {
            appareil: "Firefox sur Linux".into(),
            ip: None,
            age_ms: 1200
        }
    );
    alice
        .s(&banc)
        .accepter_defi(&defi(&cle_noeud[..16]))
        .unwrap();
}

#[test]
fn erreurs_lisibles() {
    let banc = Banc::new();
    let (alice, _) = alice_et_son_chantier();
    let bob = Tel::new();
    assert_eq!(
        bob.s(&banc).rejoindre("#rejoindre=X", "", "Bob"),
        Err("Adresse requise.".into())
    );
    let sans_code = format!("{NOEUD}/#e=id");
    assert_eq!(
        bob.s(&banc).rejoindre(&sans_code, "", "Bob"),
        Err("Code d'invitation requis.".into())
    );
    // Rien de réglé : rien à faire, pas d'erreur, pas d'heure de synchro.
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert!(
        alice
            .j
            .lock()
            .unwrap()
            .reglage(reglage::DERNIERE_SYNCHRO)
            .unwrap()
            .is_none()
    );
    alice.regler(reglage::NOEUD, NOEUD);
    *banc.force.lock().unwrap() = Some(302);
    assert!(
        alice
            .s(&banc)
            .lancer(&Options::default())
            .unwrap_err()
            .contains("proxy")
    );
    *banc.force.lock().unwrap() = Some(0);
    assert_eq!(
        alice.s(&banc).lancer(&Options::default()),
        Err("Pas de réseau".into())
    );
    *banc.force.lock().unwrap() = Some(502);
    assert_eq!(
        alice.s(&banc).lancer(&Options::default()),
        Err("Nœud : erreur 502 <html>".into())
    );
    assert_eq!(
        message_erreur(401, "{\"erreur\":\"jeton refusé\"}".as_bytes()),
        "Jeton refusé"
    );
}

#[test]
fn code_d_invitation_lisible() {
    for _ in 0..50 {
        let c = nouveau_code();
        assert_eq!(c.len(), 14);
        assert_eq!(&c[4..5], "-");
        assert_eq!(&c[9..10], "-");
        assert!(
            c.replace('-', "")
                .bytes()
                .all(|b| b"ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(&b))
        );
    }
    assert_eq!(empreinte_code(" abcd-efgh "), sha256_hex(b"ABCD-EFGH"));
}

fn boite_seule(banc: &Banc) -> Tel {
    let alice = Tel::new();
    alice
        .j
        .lock()
        .unwrap()
        .creer_entreprise("Mon entreprise", "Alice")
        .unwrap();
    alice.regler(reglage::BOITE, BOITE);
    alice.emettre("canal.creation", json!({ "client": "Client" }));
    let _ = banc;
    alice
}

#[test]
fn le_delai_conseille_par_la_boite_est_retenu() {
    let banc = Banc::new();
    let alice = boite_seule(&banc);
    // Boîte Docker : pas d'en-tête, donc pas de délai.
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert_eq!(alice.s(&banc).delai_boite().unwrap(), None);
    // Boîte sur Worker : le délai annoncé est gardé, et suit les changements.
    *banc.delai_boite.lock().unwrap() = Some(30);
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert_eq!(alice.s(&banc).delai_boite().unwrap(), Some(30));
    *banc.delai_boite.lock().unwrap() = Some(180);
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert_eq!(alice.s(&banc).delai_boite().unwrap(), Some(180));
    // L'attente est immédiate côté serveur : elle remonte aussi le délai.
    *banc.delai_boite.lock().unwrap() = Some(60);
    assert!(!alice.s(&banc).attendre_boite().unwrap());
    assert_eq!(alice.s(&banc).delai_boite().unwrap(), Some(60));
    // Redevenue sans délai (retour à une boîte Docker), le réglage s'efface.
    *banc.delai_boite.lock().unwrap() = None;
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert_eq!(alice.s(&banc).delai_boite().unwrap(), None);
}

#[test]
fn un_429_de_la_boite_donne_un_message_lisible_et_son_delai() {
    let banc = Banc::new();
    let alice = boite_seule(&banc);
    *banc.delai_boite.lock().unwrap() = Some(900);
    *banc.force_boite.lock().unwrap() = Some(429);
    let e = alice.s(&banc).lancer(&Options::default()).unwrap_err();
    assert_eq!(e, "Trop de requêtes");
    assert_eq!(alice.s(&banc).delai_boite().unwrap(), Some(900));
    // Le pointage n'est pas perdu : il reste à déposer, et part dès que la boîte répond.
    assert!(!alice.j.lock().unwrap().a_deposer().unwrap().is_empty());
    *banc.force_boite.lock().unwrap() = None;
    alice.s(&banc).lancer(&Options::default()).unwrap();
    assert!(alice.j.lock().unwrap().a_deposer().unwrap().is_empty());
}

#[test]
fn sans_reponse_l_ancien_delai_reste() {
    let banc = Banc::new();
    let alice = boite_seule(&banc);
    *banc.delai_boite.lock().unwrap() = Some(60);
    alice.s(&banc).lancer(&Options::default()).unwrap();
    *banc.force.lock().unwrap() = Some(0);
    assert!(alice.s(&banc).lancer(&Options::default()).is_err());
    assert_eq!(alice.s(&banc).delai_boite().unwrap(), Some(60));
}
