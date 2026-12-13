//! Côté appareil (ADR 0005) : rejoindre une entreprise depuis un nœud, recevoir
//! son historique, et savoir quels événements propres restent à envoyer.
//!
//! Sur un appareil, la clé `noeud.cle` est l'identité de l'appareil : le même
//! `Journal` sert au nœud et au téléphone, avec les mêmes règles d'admission.

use super::*;

/// Sort de l'admission d'une enveloppe reçue de la boîte.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Reception {
    Nouvelle,
    Connue,
    Refusee,
}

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
        let hash = r?;
        self.adopter_cle(&aleatoire::<32>())?;
        Ok(hash)
    }

    /// Clé de l'entreprise (dernière époque), si cet appareil la connaît.
    pub fn cle_entreprise(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.cle_courante()?.map(|(_, c)| c))
    }

    fn cle_courante(&self) -> Result<Option<(u32, Vec<u8>)>, String> {
        self.db
            .query_row(
                "SELECT epoque, cle FROM cles ORDER BY epoque DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Appareil qui rejoint : range la clé reçue dans l'invitation (époque 0).
    /// Refusée si l'appareil a déjà une clé différente.
    pub fn adopter_cle(&self, cle: &[u8]) -> Result<(), String> {
        if cle.len() != 32 {
            return Err("clé d'entreprise invalide".into());
        }
        match self.cle_adresse()? {
            Some(c) if c == cle => Ok(()),
            Some(_) => Err("une autre clé d'entreprise est déjà rangée".into()),
            None => self
                .db
                .execute("INSERT INTO cles (epoque, cle) VALUES (0, ?1)", [cle])
                .map(|_| ())
                .map_err(|e| e.to_string()),
        }
    }

    fn cle_boite(&self) -> Result<(u32, Vec<u8>), String> {
        self.cle_courante()?
            .ok_or_else(|| "pas de clé d'entreprise sur cet appareil".to_string())
    }

    /// Événements locaux pas encore déposés dans la boîte, déjà scellés :
    /// (hash, enveloppe), dans l'ordre du journal, puis les trousseaux (ADR 0014).
    /// Chaque événement est scellé avec la clé de la dernière rotation qui le
    /// précède dans ce journal : un membre qui lit la boîte dans l'ordre a
    /// toujours reçu la rotation avant d'en avoir besoin, et la rotation elle-même
    /// part avec la clé d'avant.
    pub fn a_deposer(&self) -> Result<Vec<(String, Vec<u8>)>, String> {
        let id = self.id_adresse()?;
        let rotations = self.rotations_connues()?;
        let mut st = self
            .db
            .prepare(
                "SELECT rang, hash, charge, sig FROM evenements
                 WHERE hash NOT IN (SELECT hash FROM deposes) ORDER BY rang",
            )
            .map_err(|e| e.to_string())?;
        let lignes: Vec<(i64, String, String, String)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        let mut sortie = vec![];
        for (rang, h, c, s) in lignes {
            let epoque = rotations
                .iter()
                .take_while(|(r, _)| *r < rang)
                .last()
                .map_or(0, |(_, e)| *e);
            let cle = self
                .cles_de(epoque)?
                .into_iter()
                .next()
                .ok_or("clé inconnue")?;
            sortie.push((h, crate::boite::sceller(&cle, epoque, &id, &c, &s)?));
        }
        sortie.extend(self.trousseaux_a_deposer()?);
        Ok(sortie)
    }

    /// Fichier local (adressé par son SHA-256) scellé pour la boîte :
    /// (nom dans la boîte, enveloppe). Refuse des octets qui n'ont pas ce hash.
    pub fn fichier_pour_boite(
        &self,
        hash: &str,
        octets: &[u8],
    ) -> Result<(String, Vec<u8>), String> {
        let (epoque, cle) = self.cle_boite()?;
        let id = self.id_adresse()?;
        let env = crate::boite::sceller_fichier(&cle, epoque, &id, hash, octets)?;
        Ok((self.nom_fichier_boite(hash)?, env))
    }

    /// Ouvre un fichier reçu de la boîte ; refuse tout ce qui n'a pas le hash attendu.
    pub fn recevoir_fichier_boite(&self, hash: &str, enveloppe: &[u8]) -> Result<Vec<u8>, String> {
        let id = self.id_adresse()?;
        let epoque = crate::boite::epoque(enveloppe).ok_or("enveloppe mal formée")?;
        self.cles_de(epoque)?
            .iter()
            .find_map(|c| crate::boite::ouvrir_fichier(c, &id, hash, enveloppe).ok())
            .ok_or_else(|| "fichier illisible".to_string())
    }

    /// Nom dans la boîte du fichier de hash `hash`, dérivé de la clé d'adresse :
    /// le même à toutes les époques.
    pub fn nom_fichier_boite(&self, hash: &str) -> Result<String, String> {
        let cle = self
            .cle_adresse()?
            .ok_or("pas de clé d'entreprise sur cet appareil")?;
        Ok(crate::boite::nom_fichier(&cle, hash))
    }

    /// La boîte a accepté cet événement.
    pub fn marquer_depose(&self, hash: &str) -> Result<(), String> {
        self.db
            .execute("INSERT OR IGNORE INTO deposes (hash) VALUES (?1)", [hash])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Ouvre une enveloppe venue de la boîte et la passe par l'admission normale :
    /// le téléphone vérifie signature, chaîne et rôle, la boîte n'est pas crue.
    /// Une enveloppe qui s'ouvre mais n'est pas admissible (elle devance son
    /// prédécesseur ou son canal) est mise en attente puis réessayée ; une
    /// enveloppe qui ne s'ouvre pas est seulement comptée comme refusée.
    pub fn recevoir_enveloppe(&mut self, octets: &[u8]) -> Result<Reception, String> {
        match self.ouvrir_et_recevoir(octets)? {
            Some(r) => {
                self.reessayer_illisibles()?;
                Ok(r)
            }
            None => {
                // Époque pas encore connue : un trousseau ou une remise l'ouvrira peut-être.
                self.garder_illisible(octets)?;
                Ok(Reception::Refusee)
            }
        }
    }

    /// Ouvre l'enveloppe avec les clés de son époque et la traite. `None` : aucune
    /// clé connue ne l'ouvre.
    pub(super) fn ouvrir_et_recevoir(
        &mut self,
        octets: &[u8],
    ) -> Result<Option<Reception>, String> {
        let id = self.id_adresse()?;
        let Some(epoque) = crate::boite::epoque(octets) else {
            return Ok(Some(Reception::Refusee));
        };
        let contenu = self
            .cles_de(epoque)?
            .iter()
            .find_map(|c| crate::boite::ouvrir(c, &id, octets).ok());
        match contenu {
            None => Ok(None),
            Some(crate::boite::Contenu::Trousseau(e, cle)) => {
                self.ranger_cle(e, &cle).map_err(|x| x.to_string())?;
                Ok(Some(Reception::Connue))
            }
            Some(crate::boite::Contenu::Evenement(charge, sig)) => {
                self.recevoir_evenement(&charge, &sig).map(Some)
            }
        }
    }

    fn recevoir_evenement(&mut self, charge: &str, sig: &str) -> Result<Reception, String> {
        let connue = self.charge_de(&sha256_hex(charge.as_bytes()))?.is_some();
        match self.ajouter(charge, sig) {
            Ok(r) => {
                // Ce qui vient de la boîte n'a pas à y retourner.
                self.marquer_depose(r["hash"].as_str().unwrap_or(""))?;
                self.reessayer_en_attente()?;
                Ok(if connue {
                    Reception::Connue
                } else {
                    Reception::Nouvelle
                })
            }
            Err(_) => {
                self.db
                    .execute(
                        "INSERT OR IGNORE INTO en_attente (hash, charge, sig) VALUES (?1, ?2, ?3)",
                        [&sha256_hex(charge.as_bytes()), charge, sig],
                    )
                    .map_err(|e| e.to_string())?;
                Ok(Reception::Refusee)
            }
        }
    }

    /// Réessaie les événements en attente tant qu'au moins un est admis.
    pub fn reessayer_en_attente(&mut self) -> Result<(), String> {
        loop {
            let mut st = self
                .db
                .prepare(
                    "SELECT charge, sig FROM en_attente
                     WHERE hash NOT IN (SELECT hash FROM evenements) ORDER BY rowid",
                )
                .map_err(|e| e.to_string())?;
            let lignes: Vec<(String, String)> = st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| e.to_string())?
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?;
            drop(st);
            let mut admis = false;
            for (charge, sig) in lignes {
                if let Ok(r) = self.ajouter(&charge, &sig) {
                    self.marquer_depose(r["hash"].as_str().unwrap_or(""))?;
                    admis = true;
                }
            }
            if !admis {
                return Ok(());
            }
        }
    }

    /// Nombre d'événements reçus mais pas encore admis.
    pub fn en_attente(&self) -> Result<u32, String> {
        self.db
            .query_row(
                "SELECT COUNT(*) FROM en_attente WHERE hash NOT IN (SELECT hash FROM evenements)",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())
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

    /// Adhésion locale, sans nœud : une fois l'historique reçu (la boîte l'a
    /// livré, invitation comprise), signe et écrit l'adhésion de cet appareil.
    pub fn adherer(&mut self, code: &str, nom: &str) -> Result<(), String> {
        let (charge, sig) = self.preparer_adhesion(code, nom)?;
        self.ajouter(&charge, &sig).map(|_| ())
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

    /// Lot lu sur le nœud : événements entiers et maillons (ADR 0012), dans l'ordre.
    pub fn recevoir_lot(&mut self, lot: &[Value]) -> Result<usize, String> {
        for (i, e) in lot.iter().enumerate() {
            if let Some(m) = e.get("maillon") {
                self.poser_maillon(m)
                    .map_err(|x| format!("événement {i} refusé : {x}"))?;
                continue;
            }
            let (Some(c), Some(s)) = (e["charge"].as_str(), e["sig"].as_str()) else {
                return Err(format!("événement {i} illisible"));
            };
            let r = self
                .ajouter(c, s)
                .map_err(|x| format!("événement {i} refusé : {x}"))?;
            let ev: Value = serde_json::from_str(c).unwrap_or_default();
            if ev["auteur"] == self.cle_publique().as_str() {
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

    /// Mes événements partis quelque part : confirmés par le nœud ou déposés dans la boîte.
    pub fn envoyes(&self) -> Result<Vec<String>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT hash FROM evenements WHERE auteur=?1
                 AND (hash IN (SELECT hash FROM confirmes) OR hash IN (SELECT hash FROM deposes))",
            )
            .map_err(|e| e.to_string())?;
        st.query_map([self.cle_publique()], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }

    /// En-tête X-Pointage-Auth pour une requête de lecture : voir `authentifier`.
    pub fn entete_auth(&self, quoi: &str) -> String {
        // Ed25519 est déterministe : deux requêtes identiques dans la même
        // milliseconde auraient la même signature, et le nœud refuse un rejeu.
        // L'horodatage est donc strictement croissant.
        static DERNIER: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
        let maintenant = now_ms();
        // Boucle de comparaison-échange plutôt que fetch_update, déprécié par les
        // versions récentes de Rust et pas encore remplacé dans les plus anciennes.
        let ordre = std::sync::atomic::Ordering::SeqCst;
        let mut d = DERNIER.load(ordre);
        let t = loop {
            let t = maintenant.max(d + 1);
            match DERNIER.compare_exchange_weak(d, t, ordre, ordre) {
                Ok(_) => break t,
                Err(actuel) => d = actuel,
            }
        };
        let sig = hex::encode(self.cle.sign(format!("{quoi} {t}").as_bytes()).to_bytes());
        format!("{}.{t}.{sig}", self.cle_publique())
    }

    /// Tous les événements, décodés pour l'affichage : charge, hash et réception.
    /// Ceux qu'un membre retiré a signés au-delà de son `seq_max` n'en font pas partie
    /// (admis par ce pair avant de connaître le retrait, ils ne comptent plus, ADR 0013).
    pub fn evenements(&self) -> Result<Vec<Value>, String> {
        let limites = self.limites_des_retires()?;
        Ok(self
            .lire_depuis(0)?
            .into_iter()
            .filter_map(|e| {
                let mut ev: Value = serde_json::from_str(e["charge"].as_str()?).ok()?;
                let auteur = ev["auteur"].as_str().unwrap_or("");
                if let Some(max) = limites.get(auteur)
                    && ev["seq"].as_i64().unwrap_or(i64::MAX) > *max
                {
                    return None;
                }
                ev["hash"] = e["hash"].clone();
                ev["recu_le"] = e["recu_le"].clone();
                Some(ev)
            })
            .collect())
    }

    /// Tout le journal de cet appareil (charge, signature), dans son ordre
    /// d'admission : un ordre que tout autre pair peut admettre tel quel. Sert à
    /// rattacher un nœud vierge par QR (ADR 0010).
    pub fn journal_complet(&self) -> Result<Vec<(String, String)>, String> {
        if !self.canaux_en_attente()?.is_empty() {
            return Err(
                "historique incomplet : des chantiers clôturés sont encore à charger".into(),
            );
        }
        self.lire_depuis(0)?
            .into_iter()
            .map(|e| match (e["charge"].as_str(), e["sig"].as_str()) {
                (Some(c), Some(s)) => Ok((c.to_string(), s.to_string())),
                _ => Err("journal illisible".to_string()),
            })
            .collect()
    }

    /// (clé, prénom, rôle effectif, ts de l'adhésion en ms) de chaque membre.
    pub fn membres(&self) -> Result<Vec<(String, String, String, i64)>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT m.cle, m.nom, m.role, COALESCE(
                    (SELECT json_extract(e.charge,'$.ts') FROM evenements e
                     WHERE e.auteur=m.cle AND e.seq=0), m.depuis)
                 FROM membres m ORDER BY m.depuis",
            )
            .map_err(|e| e.to_string())?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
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
        assert!(!tel.envoyes().unwrap().contains(&hj), "pas encore parti");
        tel.confirmer(&hj).unwrap();
        assert!(tel.a_envoyer().unwrap().is_empty());
        assert!(tel.envoyes().unwrap().contains(&hj));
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

    #[test]
    fn un_noeud_vierge_adopte_le_journal_complet_d_un_telephone() {
        let (mut alice, d1) = journal_vierge();
        alice.creer_entreprise("Mon entreprise", "Alice").unwrap();
        let exp = now_ms() + 3_600_000;
        let code_hash = |c: &str| sha256_hex(c.as_bytes());
        alice
            .emettre(
                "invitation",
                json!({"code_hash": code_hash("TECH-0001"), "role":"technicien", "expire": exp}),
            )
            .unwrap();
        // Bob rejoint, puis Alice le promeut : un événement d'Alice qui dépend de Bob.
        let (mut bob, d2) = journal_vierge();
        bob.attendre_entreprise(&alice.id_entreprise().unwrap().unwrap())
            .unwrap();
        bob.recevoir(&alice.journal_complet().unwrap()).unwrap();
        let adh = bob.preparer_adhesion("TECH-0001", "Bob").unwrap();
        alice.recevoir(&[adh]).unwrap();
        alice
            .emettre(
                "membre.role",
                json!({"membre": bob.cle_publique(), "role":"responsable"}),
            )
            .unwrap();
        alice
            .emettre(
                "invitation",
                json!({"code_hash": code_hash("NOEU-D001"), "role":"noeud", "expire": exp}),
            )
            .unwrap();

        let (mut noeud, d3) = journal_vierge();
        let lot = alice.journal_complet().unwrap();
        assert!(
            noeud.adopter(&lot[1..], "NOEU-D001").is_err(),
            "genèse en tête exigée"
        );
        assert!(
            noeud.adopter(&lot, "AUTRE-CODE").is_err(),
            "code d'une autre invitation"
        );
        noeud.adopter(&lot, "NOEU-D001").unwrap();
        assert_eq!(
            noeud.role(&bob.cle_publique()).unwrap().as_deref(),
            Some("responsable")
        );
        assert_eq!(
            noeud.role(&noeud.cle_publique()).unwrap().as_deref(),
            Some("noeud")
        );
        assert!(noeud.adopter(&lot, "NOEU-D001").is_err(), "déjà rattaché");
        for d in [d1, d2, d3] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn fichier_passe_d_un_appareil_a_l_autre_par_la_boite() {
        let (mut alice, d1) = journal_vierge();
        alice.creer_entreprise("Mon entreprise", "Alice").unwrap();
        let (bob, d2) = journal_vierge();
        bob.adopter_cle(&alice.cle_entreprise().unwrap().unwrap())
            .unwrap();
        let clair = b"photo".to_vec();
        let hash = sha256_hex(&clair);
        let (nom, env) = alice.fichier_pour_boite(&hash, &clair).unwrap();
        assert_eq!(bob.nom_fichier_boite(&hash).unwrap(), nom);
        assert_eq!(bob.recevoir_fichier_boite(&hash, &env).unwrap(), clair);
        let autre = sha256_hex(b"autre");
        assert!(bob.recevoir_fichier_boite(&autre, &env).is_err());
        std::fs::remove_dir_all(d1).unwrap();
        std::fs::remove_dir_all(d2).unwrap();
    }

    #[test]
    fn deux_appareils_se_synchronisent_par_enveloppes_seulement() {
        let (mut alice, d1) = journal_vierge();
        alice.creer_entreprise("Mon entreprise", "Alice").unwrap();
        let cle = alice.cle_entreprise().unwrap().unwrap();
        assert_eq!(cle.len(), 32);
        let canal = alice
            .emettre("canal.creation", json!({"client":"C"}))
            .unwrap();
        let code = "TECH-0001";
        let corps = json!({"code_hash": sha256_hex(code.as_bytes()), "role":"technicien", "expire": now_ms() + 3_600_000});
        alice.emettre("invitation", corps).unwrap();
        let journee = |jour: &str, base: i64| {
            json!({"canal":canal,"jour":jour,
            "depart":{"heure":base,"lieu":"atelier"},"retour":{"heure":base + 585 * 60_000,"lieu":"atelier"},
            "trajet_aller_min":45,"trajet_retour_min":50,"pause_min":45})
        };
        alice
            .emettre("pointage.journee", journee("2026-12-10", 1_797_000_000_000))
            .unwrap();

        // La boîte n'est qu'une liste d'enveloppes.
        let mut boite: Vec<Vec<u8>> = vec![];
        let deposer = |j: &Journal, boite: &mut Vec<Vec<u8>>| {
            for (h, env) in j.a_deposer().unwrap() {
                boite.push(env);
                j.marquer_depose(&h).unwrap();
            }
        };
        deposer(&alice, &mut boite);
        assert_eq!(boite.len(), 4);
        assert_eq!(alice.envoyes().unwrap().len(), 4, "déposés = envoyés");
        assert!(alice.a_deposer().unwrap().is_empty());

        let (mut bob, d2) = journal_vierge();
        assert!(bob.a_deposer().is_err(), "pas de clé, pas de boîte");
        assert!(bob.adopter_cle(&[1; 5]).is_err());
        bob.adopter_cle(&cle).unwrap();
        bob.attendre_entreprise(&alice.id_entreprise().unwrap().unwrap())
            .unwrap();
        let mut lues = 0;
        for env in &boite {
            assert_eq!(bob.recevoir_enveloppe(env).unwrap(), Reception::Nouvelle);
            lues += 1;
        }
        assert_eq!(lues, 4);
        // Rejouée : connue, rien ne casse.
        assert_eq!(
            bob.recevoir_enveloppe(&boite[0]).unwrap(),
            Reception::Connue
        );
        // Reçu de la boîte = déjà déposé : Bob ne renvoie rien.
        assert!(bob.a_deposer().unwrap().is_empty());

        bob.adherer(code, "Bob").unwrap();
        bob.emettre("pointage.journee", journee("2026-12-11", 1_797_100_000_000))
            .unwrap();
        deposer(&bob, &mut boite);
        assert_eq!(boite.len(), 6);

        for env in &boite[4..] {
            assert_eq!(alice.recevoir_enveloppe(env).unwrap(), Reception::Nouvelle);
        }
        assert_eq!(alice.verifier_tout().unwrap(), bob.verifier_tout().unwrap());
        assert_eq!(alice.membres().unwrap().len(), 2);

        // Enveloppe d'une autre entreprise : refusée sans bloquer.
        let autre = crate::boite::sceller(&[9; 32], 0, &crate::boite::id_boite(&[9; 32]), "x", "y")
            .unwrap();
        assert_eq!(
            alice.recevoir_enveloppe(&autre).unwrap(),
            Reception::Refusee
        );
        // Enveloppe valide mais événement forgé (signature fausse) : refusée.
        let forge = crate::boite::sceller(
            &cle,
            0,
            &crate::boite::id_boite(&cle),
            "{\"auteur\":\"00\"}",
            "00",
        )
        .unwrap();
        assert_eq!(
            alice.recevoir_enveloppe(&forge).unwrap(),
            Reception::Refusee
        );
        std::fs::remove_dir_all(d1).unwrap();
        std::fs::remove_dir_all(d2).unwrap();
    }

    #[test]
    fn des_enveloppes_en_desordre_sont_admises_une_fois_leurs_predecesseurs_arrives() {
        let (mut alice, d1) = journal_vierge();
        alice.creer_entreprise("Mon entreprise", "Alice").unwrap();
        let cle = alice.cle_entreprise().unwrap().unwrap();
        let canal = alice
            .emettre("canal.creation", json!({"client":"C"}))
            .unwrap();
        let jr = json!({"canal":canal,"jour":"2026-12-10",
            "depart":{"heure":1_797_000_000_000_i64,"lieu":"atelier"},"retour":{"heure":1_797_000_600_000_i64,"lieu":"atelier"},
            "trajet_aller_min":0,"trajet_retour_min":0,"pause_min":0});
        alice.emettre("pointage.journee", jr).unwrap();
        let envs: Vec<Vec<u8>> = alice
            .a_deposer()
            .unwrap()
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        assert_eq!(envs.len(), 3);

        let (mut bob, d2) = journal_vierge();
        bob.adopter_cle(&cle).unwrap();
        bob.attendre_entreprise(&alice.id_entreprise().unwrap().unwrap())
            .unwrap();
        for env in envs.iter().rev().take(2) {
            assert_eq!(bob.recevoir_enveloppe(env).unwrap(), Reception::Refusee);
        }
        assert_eq!(bob.en_attente().unwrap(), 2);
        assert_eq!(
            bob.recevoir_enveloppe(&envs[0]).unwrap(),
            Reception::Nouvelle
        );
        assert_eq!(bob.en_attente().unwrap(), 0);
        assert_eq!(bob.verifier_tout().unwrap(), alice.verifier_tout().unwrap());
        // Une enveloppe qui ne s'ouvre pas n'est pas mise en attente.
        assert_eq!(
            bob.recevoir_enveloppe(&[7; 60]).unwrap(),
            Reception::Refusee
        );
        assert_eq!(bob.en_attente().unwrap(), 0);
        std::fs::remove_dir_all(d1).unwrap();
        std::fs::remove_dir_all(d2).unwrap();
    }

    #[test]
    fn la_cle_est_en_ajout_seul() {
        let (j, d) = journal_vierge();
        assert!(j.cle_entreprise().unwrap().is_none());
        j.adopter_cle(&[3; 32]).unwrap();
        assert!(j.adopter_cle(&[4; 32]).is_err());
        assert!(j.adopter_cle(&[3; 32]).is_ok());
        assert!(j.db.execute("DELETE FROM cles", []).is_err());
        j.marquer_depose("h").unwrap();
        assert!(j.db.execute("UPDATE deposes SET hash='x'", []).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
}
