//! Messages des chantiers clôturés chargés à la demande (ADR 0012).
//!
//! Le nœud remplace un `message.*` d'un chantier clôturé par un maillon
//! `{hash, auteur, seq, prec, type, canal}`. L'appareil le pose à sa place dans
//! la chaîne de l'auteur et lui réserve son rang ; le contenu, quand il
//! arrive, doit correspondre au maillon et prend ce rang.

use super::{Journal, VERSION, hash_valide, now_ms, sha256_hex, verifier_sig};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

/// Maillons vides par (auteur, seq) : (hash, prec).
pub(super) type MaillonsVides = std::collections::HashMap<(String, i64), (String, Value)>;

/// Ce qu'un nœud peut différer : les messages, jamais ce dont dépendent heures et droits.
fn differable(type_: &str) -> bool {
    type_.starts_with("message.")
}

impl Journal {
    /// Comme `lire_depuis`, mais les messages des chantiers clôturés deviennent
    /// des maillons, sauf le dernier événement d'un auteur (rien ne fixerait son hash).
    pub fn lire_depuis_differe(&self, rang: i64) -> Result<Vec<Value>, String> {
        let mut clos = std::collections::HashMap::new();
        let mut sortie = vec![];
        for e in self.lire_depuis(rang)? {
            let ev: Value = serde_json::from_str(e["charge"].as_str().unwrap_or(""))
                .map_err(|x| x.to_string())?;
            let type_ = ev["type"].as_str().unwrap_or("");
            let canal = ev["corps"]["canal"].as_str().unwrap_or("");
            let auteur = ev["auteur"].as_str().unwrap_or("");
            let seq = ev["seq"].as_i64().unwrap_or(-1);
            if !differable(type_) || canal.is_empty() {
                sortie.push(e);
                continue;
            }
            if !clos.contains_key(canal) {
                clos.insert(canal.to_string(), self.canal_clos(canal)?);
            }
            if !clos[canal] || !self.a_un_suivant(auteur, seq)? {
                sortie.push(e);
                continue;
            }
            sortie.push(json!({
                "rang": e["rang"],
                "maillon": { "hash": e["hash"], "auteur": auteur, "seq": seq, "prec": ev["prec"],
                             "type": type_, "canal": canal },
            }));
        }
        Ok(sortie)
    }

    fn a_un_suivant(&self, auteur: &str, seq: i64) -> Result<bool, String> {
        self.db
            .query_row(
                "SELECT 1 FROM evenements WHERE auteur=?1 AND seq=?2",
                params![auteur, seq + 1],
                |_| Ok(()),
            )
            .optional()
            .map(|o| o.is_some())
            .map_err(|e| e.to_string())
    }

    /// Les messages d'un chantier, en entier, pour combler ses maillons.
    pub fn messages_du_canal(&self, canal: &str) -> Result<Vec<Value>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT rang, hash, charge, sig FROM evenements
                 WHERE type LIKE 'message.%' AND json_extract(charge, '$.corps.canal') = ?1
                 ORDER BY rang",
            )
            .map_err(|e| e.to_string())?;
        st.query_map([canal], |r| {
            Ok(
                json!({ "rang": r.get::<_, i64>(0)?, "hash": r.get::<_, String>(1)?,
                       "charge": r.get::<_, String>(2)?, "sig": r.get::<_, String>(3)? }),
            )
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())
    }

    /// Pose un maillon s'il prolonge exactement la chaîne connue de son auteur.
    /// Faux si l'événement ou le maillon sont déjà là.
    pub fn poser_maillon(&mut self, m: &Value) -> Result<bool, String> {
        let hash = m["hash"].as_str().unwrap_or("");
        let auteur = m["auteur"].as_str().unwrap_or("");
        let type_ = m["type"].as_str().unwrap_or("");
        let canal = m["canal"].as_str().unwrap_or("");
        let seq = m["seq"].as_i64().ok_or("maillon : seq manquant")?;
        if !hash_valide(hash) || !hash_valide(canal) || !differable(type_) {
            return Err("maillon invalide".into());
        }
        if self.connu(hash)? {
            return Ok(false);
        }
        if self.role(auteur)?.is_none() {
            return Err("maillon : auteur inconnu".into());
        }
        let attendu = match self.dernier(auteur)? {
            Some((s, h)) => (s + 1, Value::String(h)),
            None => (0, Value::Null),
        };
        if (seq, m["prec"].clone()) != attendu {
            return Err(format!("maillon : chaîne rompue pour {auteur}"));
        }
        let rang = self.reserver_rang()?;
        self.db
            .execute(
                "INSERT INTO maillons (hash, rang, auteur, seq, prec, type, canal) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![hash, rang, auteur, seq, m["prec"].as_str(), type_, canal],
            )
            .map_err(|e| e.to_string())?;
        Ok(true)
    }

    fn connu(&self, hash: &str) -> Result<bool, String> {
        self.db
            .query_row(
                "SELECT 1 FROM evenements WHERE hash=?1 UNION ALL SELECT 1 FROM maillons WHERE hash=?1",
                [hash],
                |_| Ok(()),
            )
            .optional()
            .map(|o| o.is_some())
            .map_err(|e| e.to_string())
    }

    /// Le prochain rang du journal, retenu pour le maillon : AUTOINCREMENT ne
    /// le redonnera pas (sqlite_sequence avancé), et le contenu le prendra.
    fn reserver_rang(&self) -> Result<i64, String> {
        let rang: i64 = self
            .db
            .query_row(
                "SELECT MAX(
                   COALESCE((SELECT seq FROM sqlite_sequence WHERE name='evenements'), 0),
                   COALESCE((SELECT MAX(rang) FROM evenements), 0),
                   COALESCE((SELECT MAX(rang) FROM maillons), 0)) + 1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        self.db
            .execute(
                "UPDATE sqlite_sequence SET seq=?1 WHERE name='evenements'",
                [rang],
            )
            .map_err(|e| e.to_string())?;
        Ok(rang)
    }

    /// Le maillon encore vide de ce hash, s'il y en a un.
    pub(super) fn maillon_vide(&self, hash: &str) -> Result<Option<Value>, String> {
        self.db
            .query_row(
                "SELECT rang, auteur, seq, prec, type, canal FROM maillons
                 WHERE hash=?1 AND hash NOT IN (SELECT hash FROM evenements)",
                [hash],
                |r| {
                    Ok(
                        json!({ "rang": r.get::<_, i64>(0)?, "auteur": r.get::<_, String>(1)?,
                               "seq": r.get::<_, i64>(2)?, "prec": r.get::<_, Option<String>>(3)?,
                               "type": r.get::<_, String>(4)?, "canal": r.get::<_, String>(5)? }),
                    )
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Remplit un maillon avec son contenu. Les règles du type ne sont pas
    /// rejouées (le chantier est clos aujourd'hui, pas quand le message a été
    /// écrit) : le contenu doit seulement être celui que la chaîne a fixé.
    pub(super) fn combler(&mut self, charge: &str, sig: &str, m: &Value) -> Result<Value, String> {
        let hash = sha256_hex(charge.as_bytes());
        let ev: Value = serde_json::from_str(charge).map_err(|_| "charge JSON invalide")?;
        let auteur = ev["auteur"].as_str().ok_or("auteur manquant")?;
        verifier_sig(auteur, charge.as_bytes(), sig)?;
        let conforme = ev["v"] == VERSION
            && ev["auteur"] == m["auteur"]
            && ev["seq"] == m["seq"]
            && ev["prec"] == m["prec"]
            && ev["type"] == m["type"]
            && ev["corps"]["canal"] == m["canal"];
        if !conforme {
            return Err("contenu différent de son maillon".into());
        }
        let recu_le = now_ms();
        self.db
            .execute(
                "INSERT INTO evenements (rang, hash, auteur, seq, type, charge, sig, recu_le) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![m["rang"].as_i64(), hash, auteur, m["seq"].as_i64(), m["type"].as_str(), charge, sig, recu_le],
            )
            .map_err(|e| e.to_string())?;
        Ok(json!({ "hash": hash, "rang": m["rang"], "recu_le": recu_le }))
    }

    /// Chantiers dont des messages attendent leur contenu.
    pub fn canaux_en_attente(&self) -> Result<Vec<String>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT DISTINCT canal FROM maillons
                 WHERE hash NOT IN (SELECT hash FROM evenements) ORDER BY rang",
            )
            .map_err(|e| e.to_string())?;
        st.query_map([], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }

    /// Maillons encore vides, par (auteur, seq) : `verifier_tout` les traverse.
    pub(super) fn maillons_vides(&self) -> Result<MaillonsVides, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT auteur, seq, hash, prec FROM maillons
                 WHERE hash NOT IN (SELECT hash FROM evenements)",
            )
            .map_err(|e| e.to_string())?;
        let lignes: Vec<(String, i64, String, Option<String>)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        Ok(lignes
            .into_iter()
            .map(|(a, s, h, p)| ((a, s), (h, p.map(Value::String).unwrap_or(Value::Null))))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    fn hashes(j: &Journal) -> Vec<String> {
        j.lire_depuis(0)
            .unwrap()
            .iter()
            .map(|e| e["hash"].as_str().unwrap().to_string())
            .collect()
    }

    /// Alice (qui joue ici le nœud), Bob technicien, un chantier clos et un ouvert.
    fn entreprise() -> (Journal, String, String, Vec<std::path::PathBuf>) {
        let (mut alice, d1) = journal_vierge();
        alice.creer_entreprise("Mon entreprise", "Alice").unwrap();
        let exp = now_ms() + 3_600_000;
        for code in ["TECH-0001", "TECH-0002"] {
            alice
                .emettre(
                    "invitation",
                    json!({"code_hash": sha256_hex(code.as_bytes()), "role":"technicien", "expire": exp}),
                )
                .unwrap();
        }
        let (mut bob, d2) = journal_vierge();
        bob.attendre_entreprise(&alice.id_entreprise().unwrap().unwrap())
            .unwrap();
        bob.recevoir(&alice.journal_complet().unwrap()).unwrap();
        let adh = bob.preparer_adhesion("TECH-0001", "Bob").unwrap();
        alice.recevoir(&[adh]).unwrap();
        let clos = alice
            .emettre("canal.creation", json!({"client":"Ancien"}))
            .unwrap();
        let ouvert = alice
            .emettre("canal.creation", json!({"client":"Actuel"}))
            .unwrap();
        bob.recevoir(&alice.journal_complet().unwrap()[2..])
            .unwrap();
        for t in ["un", "deux"] {
            alice
                .emettre("message.texte", json!({"canal": clos, "texte": t}))
                .unwrap();
        }
        // Dernier événement de Bob : jamais différé, rien ne fixe son hash.
        let mb = bob
            .emettre("message.texte", json!({"canal": clos, "texte": "bob"}))
            .unwrap();
        alice.recevoir(&bob.a_envoyer().unwrap()).unwrap();
        alice
            .emettre("canal.cloture", json!({"canal": clos}))
            .unwrap();
        alice
            .emettre("message.texte", json!({"canal": ouvert, "texte": "trois"}))
            .unwrap();
        (alice, clos, mb, vec![d1, d2])
    }

    fn nouvel_appareil(alice: &Journal) -> Journal {
        let (mut carol, _) = journal_vierge();
        carol
            .attendre_entreprise(&alice.id_entreprise().unwrap().unwrap())
            .unwrap();
        carol
    }

    #[test]
    fn les_messages_d_un_chantier_clos_arrivent_en_maillons_puis_a_l_ouverture() {
        let (mut alice, clos, mb, _) = entreprise();
        let lot = alice.lire_depuis_differe(0).unwrap();
        let maillons: Vec<_> = lot.iter().filter(|e| e.get("maillon").is_some()).collect();
        assert_eq!(
            maillons.len(),
            2,
            "les deux messages d'Alice, pas celui de Bob"
        );
        assert!(lot.iter().any(|e| e["hash"] == mb.as_str()));

        let mut carol = nouvel_appareil(&alice);
        carol.recevoir_lot(&lot).unwrap();
        assert_eq!(carol.canaux_en_attente().unwrap(), vec![clos.clone()]);
        assert_eq!(carol.verifier_tout().unwrap(), lot.len() - 2);
        assert!(carol.journal_complet().is_err(), "rattacher exige tout");

        // La chaîne d'Alice continue par-dessus les maillons.
        let rang = lot.last().unwrap()["rang"].as_i64().unwrap();
        alice
            .emettre(
                "pointage.journee",
                json!({"canal": clos, "jour": "2026-12-12", "apercu": "x"}),
            )
            .ok();
        alice
            .emettre("message.texte", json!({"canal": clos, "texte": "refusé"}))
            .ok();
        let suite = alice.lire_depuis_differe(rang).unwrap();
        carol.recevoir_lot(&suite).unwrap();

        // Ouverture du fil : le contenu prend les rangs réservés, l'ordre est celui d'Alice.
        carol
            .recevoir_lot(&alice.messages_du_canal(&clos).unwrap())
            .unwrap();
        assert!(carol.canaux_en_attente().unwrap().is_empty());
        carol.verifier_tout().unwrap();
        assert_eq!(hashes(&carol), hashes(&alice));
        assert!(carol.journal_complet().is_ok());
    }

    #[test]
    fn un_maillon_hors_chaine_ou_un_contenu_qui_ne_correspond_pas_est_refuse() {
        let (alice, clos, _, _) = entreprise();
        let lot = alice.lire_depuis_differe(0).unwrap();
        let i = lot.iter().position(|e| e.get("maillon").is_some()).unwrap();
        let mut carol = nouvel_appareil(&alice);
        carol.recevoir_lot(&lot[..i]).unwrap();

        let mut faux = lot[i]["maillon"].clone();
        faux["seq"] = json!(faux["seq"].as_i64().unwrap() + 1);
        assert!(carol.poser_maillon(&faux).is_err(), "trou dans la chaîne");
        let mut faux = lot[i]["maillon"].clone();
        faux["type"] = json!("pointage.journee");
        assert!(
            carol.poser_maillon(&faux).is_err(),
            "seuls les messages se diffèrent"
        );

        // Maillon posé avec un autre canal : le vrai contenu ne le comble pas.
        let mut autre = lot[i]["maillon"].clone();
        autre["canal"] = json!("f".repeat(64));
        assert!(carol.poser_maillon(&autre).unwrap());
        let vrai = alice
            .messages_du_canal(&clos)
            .unwrap()
            .into_iter()
            .find(|e| e["hash"] == lot[i]["maillon"]["hash"])
            .unwrap();
        let (c, s) = (
            vrai["charge"].as_str().unwrap(),
            vrai["sig"].as_str().unwrap(),
        );
        assert!(carol.ajouter(c, s).is_err());
        assert!(
            !carol.poser_maillon(&lot[i]["maillon"]).unwrap(),
            "déjà posé"
        );
    }
}
