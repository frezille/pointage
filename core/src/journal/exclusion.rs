//! Retrait d'un membre (ADR 0013). Un responsable signe `membre.exclusion` avec
//! `seq_max`, le dernier numéro de la chaîne du membre qu'il connaît : tout pair
//! admet la suite de cette chaîne jusqu'à `seq_max`, et rien au-delà, quel que
//! soit l'ordre dans lequel les événements lui arrivent.

use super::{Journal, texte_valide_car};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;
use std::collections::HashMap;

/// Rôle effectif d'un membre retiré : aucun droit, ni lecture ni écriture.
pub const RETIRE: &str = "retire";

impl Journal {
    /// Cible existante, pas encore retirée, autre que l'émetteur ; jamais le dernier responsable.
    pub(super) fn admettre_exclusion(&self, emetteur: &str, corps: &Value) -> Result<(), String> {
        let cible = corps["membre"].as_str().unwrap_or("");
        if cible == emetteur {
            return Err("retrait : on ne se retire pas soi-même".into());
        }
        let role = self.role(cible)?.ok_or("retrait : membre inconnu")?;
        if role == RETIRE {
            return Err("retrait : membre déjà retiré".into());
        }
        if !corps["seq_max"].as_i64().is_some_and(|s| s >= -1) {
            return Err("retrait : seq_max entier, -1 au moins".into());
        }
        if let Some(m) = corps.get("motif") {
            texte_valide_car(m, 200).ok_or("retrait : motif de 200 caractères au plus")?;
        }
        if role == "responsable" && self.responsables()? <= 1 {
            return Err("retrait : il faut au moins un responsable".into());
        }
        Ok(())
    }

    fn responsables(&self) -> Result<i64, String> {
        self.db
            .query_row(
                "SELECT COUNT(*) FROM membres WHERE role='responsable'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())
    }

    /// Garde l'ancien rôle et seq_max dans `exclus`, puis passe le rôle effectif à « retiré ».
    pub(super) fn indexer_exclusion(
        &self,
        par: &str,
        corps: &Value,
        le: i64,
    ) -> rusqlite::Result<usize> {
        let cible = corps["membre"].as_str().unwrap_or("");
        self.db.execute(
            "INSERT INTO exclus (cle, seq_max, role_avant, le, par)
             SELECT cle, ?2, role, ?3, ?4 FROM membres WHERE cle=?1",
            params![cible, corps["seq_max"].as_i64(), le, par],
        )?;
        self.db.execute(
            "UPDATE membres SET role=?1 WHERE cle=?2",
            params![RETIRE, cible],
        )
    }

    /// Rôle d'un membre retiré pour un événement de sa chaîne : l'ancien jusqu'à
    /// seq_max, refus au-delà.
    pub(super) fn role_avant_retrait(&self, cle: &str, seq: i64) -> Result<String, String> {
        let (seq_max, role): (i64, String) = self
            .db
            .query_row(
                "SELECT seq_max, role_avant FROM exclus WHERE cle=?1",
                [cle],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or("membre retiré")?;
        if seq > seq_max {
            return Err("membre retiré de l'équipe".into());
        }
        Ok(role)
    }

    /// seq_max de chaque membre retiré.
    pub(super) fn limites_des_retires(&self) -> Result<HashMap<String, i64>, String> {
        let mut st = self
            .db
            .prepare("SELECT cle, seq_max FROM exclus")
            .map_err(|e| e.to_string())?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }

    /// Dernier numéro de la chaîne d'un membre connu ici (maillons compris), -1 si aucun.
    pub fn dernier_seq(&self, cle: &str) -> Result<i64, String> {
        Ok(self.dernier(cle)?.map_or(-1, |(s, _)| s))
    }

    /// (date du retrait, clé du responsable, rôle tenu avant) d'un membre retiré.
    pub fn retrait(&self, cle: &str) -> Result<Option<(i64, String, String)>, String> {
        self.db
            .query_row(
                "SELECT le, par, role_avant FROM exclus WHERE cle=?1",
                [cle],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use ed25519_dalek::SigningKey;
    use serde_json::json;

    fn retirer(
        j: &mut Journal,
        (k, cle, prec): &(SigningKey, String, String),
        seq: i64,
        cible: &str,
        seq_max: i64,
    ) -> Result<String, String> {
        let corps = json!({"membre": cible, "seq_max": seq_max, "apercu": "x"});
        let e = ev(k, cle, seq, Some(prec), "membre.exclusion", corps);
        j.ajouter(&e.0, &e.1).map(|_| h(&e))
    }

    fn creation(
        j: &mut Journal,
        (k, cle, prec): &(SigningKey, String, String),
        seq: i64,
    ) -> Result<String, String> {
        let e = ev(
            k,
            cle,
            seq,
            Some(prec),
            "canal.creation",
            json!({"client": "C"}),
        );
        j.ajouter(&e.0, &e.1).map(|_| h(&e))
    }

    #[test]
    fn un_membre_retire_ne_lit_ni_n_ecrit_plus() {
        let (mut j, d, resp, tech) = equipe_de_deux();
        retirer(&mut j, &resp, 3, &tech.1, 0).unwrap();
        assert_eq!(j.role(&tech.1).unwrap().as_deref(), Some(RETIRE));
        assert!(j.retrait(&tech.1).unwrap().is_some());
        // Seq 1 > seq_max 0 : refusé, quel que soit le type.
        let e = ev(
            &tech.0,
            &tech.1,
            1,
            Some(&tech.2),
            "message.texte",
            json!({"texte":"x"}),
        );
        assert!(j.ajouter(&e.0, &e.1).unwrap_err().contains("retiré"));
        // Plus de lecture : l'en-tête signé est refusé.
        let t = now_ms_test();
        let sig = hex::encode(
            ed25519_dalek::Signer::sign(&tech.0, format!("GET /api/evenements {t}").as_bytes())
                .to_bytes(),
        );
        let entete = format!("{}.{t}.{sig}", tech.1);
        assert!(j.authentifier(&entete, "GET /api/evenements").is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    fn now_ms_test() -> i64 {
        crate::journal::now_ms()
    }

    #[test]
    fn la_chaine_jusqu_a_seq_max_reste_admise() {
        // Le responsable promeut le technicien pour qu'il crée un chantier hors ligne.
        let (mut j, d, resp, tech) = equipe_de_deux();
        let h1 = {
            let corps = json!({"membre": tech.1, "role": "responsable", "apercu": "x"});
            let e = ev(&resp.0, &resp.1, 3, Some(&resp.2), "membre.role", corps);
            j.ajouter(&e.0, &e.1).unwrap();
            h(&e)
        };
        let resp = (resp.0, resp.1, h1);
        // Le chantier hors ligne (seq 1) n'est pas encore arrivé ; le retrait le couvre.
        let hors_ligne = ev(
            &tech.0,
            &tech.1,
            1,
            Some(&tech.2),
            "canal.creation",
            json!({"client": "C"}),
        );
        retirer(&mut j, &resp, 4, &tech.1, 1).unwrap();
        j.ajouter(&hors_ligne.0, &hors_ligne.1).unwrap();
        let suite = (tech.0, tech.1, h(&hors_ligne));
        assert!(creation(&mut j, &suite, 2).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn evenements_au_dela_de_seq_max_ignores_a_l_affichage() {
        let (mut j, d, resp, tech) = equipe_de_deux();
        // Admis avant que ce pair connaisse le retrait (seq_max 0).
        let e = ev(&tech.0, &tech.1, 1, Some(&tech.2), "x.inconnu", json!({}));
        j.ajouter(&e.0, &e.1).unwrap();
        let avant = j.evenements().unwrap().len();
        retirer(&mut j, &resp, 3, &tech.1, 0).unwrap();
        let apres = j.evenements().unwrap();
        assert_eq!(
            apres.len(),
            avant,
            "retrait affiché, événement seq 1 masqué"
        );
        assert!(apres.iter().all(|x| x["hash"] != h(&e).as_str()));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn retrait_refuse_dans_les_cas_interdits() {
        let (mut j, d, resp, tech) = equipe_de_deux();
        // Un technicien ne retire personne.
        assert!(retirer(&mut j, &tech, 1, &resp.1, 2).is_err());
        // Pas soi-même, pas une clé inconnue, seq_max invalide, motif trop long.
        assert!(retirer(&mut j, &resp, 3, &resp.1, 2).is_err());
        assert!(retirer(&mut j, &resp, 3, &appareil().1, 0).is_err());
        assert!(retirer(&mut j, &resp, 3, &tech.1, -2).is_err());
        let corps = json!({"membre": tech.1, "seq_max": 0, "motif": "x".repeat(201)});
        let e = ev(
            &resp.0,
            &resp.1,
            3,
            Some(&resp.2),
            "membre.exclusion",
            corps,
        );
        assert!(j.ajouter(&e.0, &e.1).is_err());
        // Déjà retiré, puis aucun changement de rôle possible.
        let h1 = retirer(&mut j, &resp, 3, &tech.1, 0).unwrap();
        let resp = (resp.0, resp.1, h1);
        assert!(retirer(&mut j, &resp, 4, &tech.1, 0).is_err());
        let corps = json!({"membre": tech.1, "role": "responsable", "apercu": "x"});
        let e = ev(&resp.0, &resp.1, 4, Some(&resp.2), "membre.role", corps);
        assert!(j.ajouter(&e.0, &e.1).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn le_noeud_peut_etre_retire() {
        let (mut j, d, resp, _) = equipe_de_deux();
        let noeud = j.cle_publique();
        retirer(&mut j, &resp, 3, &noeud, 0).unwrap();
        assert_eq!(j.role(&noeud).unwrap().as_deref(), Some(RETIRE));
        std::fs::remove_dir_all(d).unwrap();
    }
}
