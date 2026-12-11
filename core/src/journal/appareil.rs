//! Côté appareil (ADR 0005) : rejoindre une entreprise depuis un nœud, recevoir
//! son historique, et savoir quels événements propres restent à envoyer.
//!
//! Sur un appareil, la clé `noeud.cle` est l'identité de l'appareil : le même
//! `Journal` sert au nœud et au téléphone, avec les mêmes règles d'admission.

use super::*;

impl Journal {
    /// Seule genèse que cet appareil admettra : le `e` de son invitation.
    /// Sans effet une fois l'entreprise connue.
    pub fn attendre_entreprise(&mut self, id: &str) -> Result<(), String> {
        if self.id_entreprise()?.is_none() {
            self.entreprise_attendue = Some(id.to_string());
        }
        Ok(())
    }

    /// Mode autonome (ADR 0002) : l'entreprise naît sur cet appareil, qui en
    /// devient le premier responsable (la genèse crée aussi son membre, comme
    /// dans la PWA). Refusé si l'appareil a déjà une entreprise ou une chaîne.
    pub fn creer_entreprise(&mut self, entreprise: &str, prenom: &str) -> Result<String, String> {
        if self.entreprise()?.is_some() || self.dernier(&self.cle_publique())?.is_some() {
            return Err("appareil déjà rattaché à une entreprise".into());
        }
        // La genèse n'est admise que par adoption : on l'ouvre le temps de cet appel.
        self.adoption = true;
        let r = self.emettre(
            "entreprise",
            json!({ "nom": entreprise.trim(), "responsable": prenom.trim() }),
        );
        self.adoption = false;
        r
    }

    /// Signe l'adhésion (premier événement de l'appareil) sans l'écrire : elle
    /// n'est admissible qu'une fois l'invitation connue, donc après réception
    /// de l'historique. Le nœud la valide et la renverra avec le reste.
    pub fn preparer_adhesion(&self, code: &str, nom: &str) -> Result<(String, String), String> {
        let auteur = self.cle_publique();
        if self.dernier(&auteur)?.is_some() {
            return Err("appareil déjà inscrit".into());
        }
        texte_valide(&json!(nom), 80).ok_or("prénom requis")?;
        let corps = json!({ "code": normaliser_code(code), "nom": nom.trim() });
        let charge = json!({"v":VERSION,"auteur":auteur,"seq":0,"prec":null,"ts":now_ms(),"type":"membre","corps":corps})
            .to_string();
        let sig = hex::encode(self.cle.sign(charge.as_bytes()).to_bytes());
        Ok((charge, sig))
    }

    /// Ajoute un lot reçu d'un pair, dans l'ordre. Les événements propres reçus
    /// sont, par définition, confirmés. S'arrête au premier refus.
    pub fn recevoir(&mut self, lot: &[(String, String)]) -> Result<usize, String> {
        let moi = self.cle_publique();
        for (i, (charge, sig)) in lot.iter().enumerate() {
            let r = self
                .ajouter(charge, sig)
                .map_err(|x| format!("événement {i} refusé : {x}"))?;
            let ev: Value = serde_json::from_str(charge).unwrap_or_default();
            if ev["auteur"] == moi.as_str() {
                self.confirmer(r["hash"].as_str().unwrap_or(""))?;
            }
        }
        Ok(lot.len())
    }

    /// Le nœud a accepté cet événement propre.
    pub fn confirmer(&self, hash: &str) -> Result<(), String> {
        self.db
            .execute("INSERT OR IGNORE INTO confirmes (hash) VALUES (?1)", [hash])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Événements propres pas encore confirmés, dans l'ordre de la chaîne.
    pub fn a_envoyer(&self) -> Result<Vec<(String, String)>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT charge, sig FROM evenements
                 WHERE auteur=?1 AND hash NOT IN (SELECT hash FROM confirmes) ORDER BY seq",
            )
            .map_err(|e| e.to_string())?;
        st.query_map([self.cle_publique()], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }

    /// En-tête X-Pointage-Auth pour une requête de lecture : voir `authentifier`.
    pub fn entete_auth(&self, quoi: &str) -> String {
        let t = now_ms();
        let sig = hex::encode(self.cle.sign(format!("{quoi} {t}").as_bytes()).to_bytes());
        format!("{}.{t}.{sig}", self.cle_publique())
    }

    /// Tous les événements, décodés pour l'affichage : charge, hash et réception.
    pub fn evenements(&self) -> Result<Vec<Value>, String> {
        Ok(self
            .lire_depuis(0)?
            .into_iter()
            .filter_map(|e| {
                let mut ev: Value = serde_json::from_str(e["charge"].as_str()?).ok()?;
                ev["hash"] = e["hash"].clone();
                ev["recu_le"] = e["recu_le"].clone();
                Some(ev)
            })
            .collect())
    }

    /// (clé, prénom, rôle) de chaque membre.
    pub fn membres(&self) -> Result<Vec<(String, String, String)>, String> {
        let mut st = self
            .db
            .prepare("SELECT cle, nom, role FROM membres ORDER BY depuis")
            .map_err(|e| e.to_string())?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    fn lot(j: &Journal) -> Vec<(String, String)> {
        j.lire_depuis(0)
            .unwrap()
            .into_iter()
            .map(|e| {
                (
                    e["charge"].as_str().unwrap().to_string(),
                    e["sig"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn un_appareil_rejoint_recoit_l_historique_et_envoie_sa_journee() {
        let (mut noeud, d, k, cle, dernier) = entreprise_adoptee();
        let i = invitation(&k, &cle, 2, &dernier, "TECH-0001", "technicien");
        noeud.ajouter(&i.0, &i.1).unwrap();
        let c = ev(
            &k,
            &cle,
            3,
            Some(&h(&i)),
            "canal.creation",
            json!({"client":"C"}),
        );
        noeud.ajouter(&c.0, &c.1).unwrap();

        let (mut tel, d2) = journal_vierge();
        let adh = tel.preparer_adhesion(" tech-0001 ", "Bob").unwrap();
        noeud.ajouter(&adh.0, &adh.1).unwrap();
        tel.attendre_entreprise(&noeud.id_entreprise().unwrap().unwrap())
            .unwrap();
        tel.recevoir(&lot(&noeud)).unwrap();
        assert_eq!(
            tel.role(&tel.cle_publique()).unwrap().as_deref(),
            Some("technicien")
        );
        assert!(
            tel.a_envoyer().unwrap().is_empty(),
            "adhésion reçue = confirmée"
        );
        assert!(tel.preparer_adhesion("X", "Bob").is_err(), "déjà inscrit");

        let ret: i64 = 1_797_000_000_000 + 585 * 60_000;
        let jr = json!({"canal":h(&c),"jour":"2026-12-10",
            "depart":{"heure":1_797_000_000_000i64,"lieu":"atelier"},"retour":{"heure":ret,"lieu":"atelier"},
            "trajet_aller_min":45,"trajet_retour_min":50,"pause_min":45});
        let hj = tel.emettre("pointage.journee", jr).unwrap();
        let envoi = tel.a_envoyer().unwrap();
        assert_eq!(envoi.len(), 1);
        let r = noeud.ajouter(&envoi[0].0, &envoi[0].1).unwrap();
        assert_eq!(r["hash"], hj.as_str());
        tel.confirmer(&hj).unwrap();
        assert!(tel.a_envoyer().unwrap().is_empty());
        // Réception à nouveau : rien ne casse, rien ne se duplique.
        tel.recevoir(&lot(&noeud)).unwrap();
        assert_eq!(tel.verifier_tout().unwrap(), noeud.verifier_tout().unwrap());
        assert!(
            noeud
                .authentifier(
                    &tel.entete_auth("GET /api/evenements"),
                    "GET /api/evenements"
                )
                .is_ok()
        );
        std::fs::remove_dir_all(d).unwrap();
        std::fs::remove_dir_all(d2).unwrap();
    }

    #[test]
    fn un_appareil_cree_son_entreprise_puis_le_noeud_l_adopte() {
        let (mut tel, d) = journal_vierge();
        assert!(tel.creer_entreprise("Mon entreprise", " ").is_err());
        tel.creer_entreprise("Mon entreprise", "Alice").unwrap();
        assert_eq!(tel.entreprise().unwrap().as_deref(), Some("Mon entreprise"));
        assert_eq!(
            tel.role(&tel.cle_publique()).unwrap().as_deref(),
            Some("responsable")
        );
        assert!(
            tel.creer_entreprise("Autre", "Alice").is_err(),
            "une seule genèse"
        );
        let c = tel
            .emettre("canal.creation", json!({"client":"C"}))
            .unwrap();
        let jr = json!({"canal":c,"jour":"2026-12-10",
            "depart":{"heure":1_797_000_000_000i64,"lieu":"atelier"},
            "retour":{"heure":1_797_000_000_000i64 + 585 * 60_000,"lieu":"atelier"},
            "trajet_aller_min":45,"trajet_retour_min":50,"pause_min":45});
        tel.emettre("pointage.journee", jr).unwrap();
        // Rejouer un événement connu est sans effet.
        let g2 = tel.a_envoyer().unwrap()[0].clone();
        assert!(
            tel.ajouter(&g2.0, &g2.1).is_ok(),
            "déjà connue : idempotent"
        );

        // Plus tard : invitation du nœud, puis envoi de tout l'historique.
        let code = "NOEUD-0001";
        let corps = json!({"code_hash": sha256_hex(code.as_bytes()), "role":"noeud", "expire": now_ms() + 3_600_000});
        tel.emettre("invitation", corps).unwrap();
        let envoi = tel.a_envoyer().unwrap();
        assert_eq!(envoi.len(), 4);
        let (mut noeud, d2) = journal_vierge();
        noeud.adopter(&envoi, code).unwrap();
        assert_eq!(
            noeud.entreprise().unwrap().as_deref(),
            Some("Mon entreprise")
        );
        assert_eq!(
            noeud.role(&noeud.cle_publique()).unwrap().as_deref(),
            Some("noeud")
        );
        // Le téléphone reçoit l'adhésion du nœud et tout est confirmé.
        tel.recevoir(&lot(&noeud)).unwrap();
        assert!(tel.a_envoyer().unwrap().is_empty());
        assert_eq!(tel.verifier_tout().unwrap(), noeud.verifier_tout().unwrap());
        std::fs::remove_dir_all(d).unwrap();
        std::fs::remove_dir_all(d2).unwrap();
    }

    #[test]
    fn un_appareil_refuse_une_autre_entreprise() {
        let (noeud, d, ..) = entreprise_adoptee();
        let (mut tel, d2) = journal_vierge();
        assert!(
            tel.recevoir(&lot(&noeud)).is_err(),
            "aucune genèse attendue"
        );
        tel.attendre_entreprise(&"0".repeat(64)).unwrap();
        assert!(
            tel.recevoir(&lot(&noeud)).is_err(),
            "pas la genèse de l'invitation"
        );
        assert_eq!(tel.verifier_tout().unwrap(), 0);
        std::fs::remove_dir_all(d).unwrap();
        std::fs::remove_dir_all(d2).unwrap();
    }
}
