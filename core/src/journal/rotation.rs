//! Rotation de la clé de la boîte aux lettres (ADR 0014).
//!
//! La clé d'époque 0 donne l'adresse de la boîte (identifiant, jeton) et ne sert
//! plus qu'à cela et à l'historique. Une rotation tire la clé de l'époque
//! suivante et la remet, chiffrée, à chaque membre restant par un événement
//! `boite.cle`. Un trousseau déposé dans la boîte (clé précédente scellée par
//! la nouvelle) permet à qui a la clé courante de relire tout l'historique.

use super::{Journal, aleatoire, hash_valide, sha256_hex};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

/// Plus grande époque acceptée : laisse de la marge sous u32.
const EPOQUE_MAX: i64 = 1 << 30;

/// Étage 2 de `boite.cle` : époque positive, au moins une remise bien formée. Les
/// destinataires ne sont pas vérifiés : une rotation concurrente d'un retrait ne
/// doit pas bloquer la chaîne de son auteur.
pub(super) fn admettre_boite_cle(corps: &Value) -> Result<(), String> {
    if !corps["epoque"]
        .as_i64()
        .is_some_and(|e| (1..=EPOQUE_MAX).contains(&e))
    {
        return Err("clé : époque de 1 à 2^30".into());
    }
    let cles = corps["cles"].as_object().ok_or("clé : remises attendues")?;
    let bien_formee = |(m, r): (&String, &Value)| {
        hash_valide(m)
            && r.as_str()
                .is_some_and(|r| r.len() <= 512 && r.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    if cles.is_empty() || cles.len() > 500 || !cles.iter().all(bien_formee) {
        return Err("clé : remises mal formées".into());
    }
    Ok(())
}

impl Journal {
    /// Range la clé qui revient à cet appareil, s'il est parmi les destinataires.
    pub(super) fn indexer_boite_cle(&self, corps: &Value) -> rusqlite::Result<()> {
        let Some(remise) = corps["cles"][self.cle_publique()].as_str() else {
            return Ok(());
        };
        let epoque = corps["epoque"].as_i64().unwrap_or(0) as u32;
        // Une remise illisible ne doit pas faire refuser l'événement : il reste au journal.
        if let Ok(cle) = crate::boite::recuperer_cle(&self.cle, remise) {
            self.ranger_cle(epoque, &cle)?;
        }
        Ok(())
    }

    /// Range la clé d'une époque. Une seconde clé pour la même époque (rotation
    /// concurrente) est gardée à part, pour ouvrir.
    pub(super) fn ranger_cle(&self, epoque: u32, cle: &[u8]) -> rusqlite::Result<()> {
        let n = self.db.execute(
            "INSERT OR IGNORE INTO cles (epoque, cle) VALUES (?1, ?2)",
            params![epoque, cle],
        )?;
        if n == 0 {
            self.db.execute(
                "INSERT OR IGNORE INTO cles_concurrentes (cle, epoque)
                 SELECT ?1, ?2 WHERE NOT EXISTS (SELECT 1 FROM cles WHERE cle=?1)",
                params![cle, epoque],
            )?;
        }
        Ok(())
    }

    /// Clé d'époque 0 : elle fixe l'adresse de la boîte.
    pub fn cle_adresse(&self) -> Result<Option<Vec<u8>>, String> {
        self.db
            .query_row("SELECT cle FROM cles WHERE epoque=0", [], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Identifiant de la boîte de l'entreprise.
    pub(super) fn id_adresse(&self) -> Result<String, String> {
        let c = self
            .cle_adresse()?
            .ok_or("pas de clé d'entreprise sur cet appareil")?;
        Ok(crate::boite::id_boite(&c))
    }

    /// Toutes les clés connues d'une époque.
    pub(super) fn cles_de(&self, epoque: u32) -> Result<Vec<Vec<u8>>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT cle FROM cles WHERE epoque=?1
                 UNION ALL SELECT cle FROM cles_concurrentes WHERE epoque=?1",
            )
            .map_err(|e| e.to_string())?;
        st.query_map([epoque], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }

    /// Clé de la plus grande époque strictement inférieure à `epoque`.
    pub(super) fn cle_avant(&self, epoque: u32) -> Result<(u32, Vec<u8>), String> {
        self.db
            .query_row(
                "SELECT epoque, cle FROM cles WHERE epoque < ?1 ORDER BY epoque DESC LIMIT 1",
                [epoque],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| "clé précédente inconnue".to_string())
    }

    /// (rang, époque) des rotations du journal dont cet appareil a la clé, par rang
    /// croissant. Un événement se scelle avec la dernière rotation qui le précède.
    pub(super) fn rotations_connues(&self) -> Result<Vec<(i64, u32)>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT e.rang, json_extract(e.charge,'$.corps.epoque') FROM evenements e
                 WHERE e.type='boite.cle'
                   AND EXISTS (SELECT 1 FROM cles c WHERE c.epoque=json_extract(e.charge,'$.corps.epoque'))
                 ORDER BY e.rang",
            )
            .map_err(|e| e.to_string())?;
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())
    }

    /// Époque de la clé courante (0 sans rotation).
    pub fn epoque_courante(&self) -> Result<u32, String> {
        self.db
            .query_row("SELECT COALESCE(MAX(epoque), 0) FROM cles", [], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())
    }

    /// Appareil qui rejoint avec un lien d'une époque > 0 : clé d'adresse et clé
    /// courante. Les époques intermédiaires viendront des trousseaux.
    pub fn adopter_cles(&self, adresse: &[u8], epoque: u32, courante: &[u8]) -> Result<(), String> {
        self.adopter_cle(adresse)?;
        if epoque > 0 {
            if courante.len() != 32 {
                return Err("clé d'entreprise invalide".into());
            }
            self.ranger_cle(epoque, courante)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Responsable : tire la clé de l'époque suivante et la remet à chaque membre
    /// en place (nœud et retirés exclus), lui compris. Rend le hash de `boite.cle`.
    pub fn tourner_cle(&mut self) -> Result<String, String> {
        if self.role(&self.cle_publique())?.as_deref() != Some("responsable") {
            return Err("réservé aux responsables".into());
        }
        if self.cle_adresse()?.is_none() {
            return Err("pas de clé d'entreprise sur cet appareil".into());
        }
        let epoque = self.epoque_courante()? + 1;
        let cle = aleatoire::<32>();
        let mut cles = serde_json::Map::new();
        for (membre, _, role, _) in self.membres()? {
            // Ni le nœud (il ne lit pas la boîte), ni les retirés (rôle RETIRE).
            if matches!(role.as_str(), "responsable" | "technicien") {
                let remise = crate::boite::remettre_cle(&membre, &cle)?;
                cles.insert(membre, Value::String(remise));
            }
        }
        self.emettre(
            "boite.cle",
            json!({ "epoque": epoque, "cles": cles, "apercu": "Clé de l'équipe changée" }),
        )
    }

    /// Trousseaux que cet appareil doit déposer : un par époque qu'il a créée.
    /// Identifiant de dépôt : « trousseau-<époque>-<hash de l'événement> ».
    pub(super) fn trousseaux_a_deposer(&self) -> Result<Vec<(String, Vec<u8>)>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT hash, json_extract(charge,'$.corps.epoque') FROM evenements
                 WHERE type='boite.cle' AND auteur=?1",
            )
            .map_err(|e| e.to_string())?;
        let miens: Vec<(String, i64)> = st
            .query_map([self.cle_publique()], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        let id = self.id_adresse()?;
        let mut sortie = vec![];
        for (hash, epoque) in miens {
            let nom = format!("trousseau-{epoque}-{hash}");
            if self.deja_depose(&nom)? {
                continue;
            }
            let epoque = epoque as u32;
            let Some(cle) = self.cle_de_mon_evenement(epoque)? else {
                continue;
            };
            let (prec, cle_prec) = self.cle_avant(epoque)?;
            let env = crate::boite::sceller_trousseau(&cle, epoque, &id, prec, &cle_prec)?;
            sortie.push((nom, env));
        }
        Ok(sortie)
    }

    /// Clé d'une époque que cet appareil a créée (celle de `cles` ou une concurrente).
    fn cle_de_mon_evenement(&self, epoque: u32) -> Result<Option<Vec<u8>>, String> {
        Ok(self.cles_de(epoque)?.into_iter().next())
    }

    pub(super) fn deja_depose(&self, hash: &str) -> Result<bool, String> {
        self.db
            .query_row("SELECT 1 FROM deposes WHERE hash=?1", [hash], |_| Ok(()))
            .optional()
            .map(|o| o.is_some())
            .map_err(|e| e.to_string())
    }

    /// Garde une enveloppe qu'aucune clé connue n'ouvre, pour la rouvrir plus tard.
    pub(super) fn garder_illisible(&self, octets: &[u8]) -> Result<(), String> {
        self.db
            .execute(
                "INSERT OR IGNORE INTO illisibles (hash, octets) VALUES (?1, ?2)",
                params![sha256_hex(octets), octets],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Rouvre les enveloppes illisibles tant qu'une nouvelle clé en ouvre une.
    pub fn reessayer_illisibles(&mut self) -> Result<(), String> {
        loop {
            let mut st = self
                .db
                .prepare("SELECT hash, octets FROM illisibles ORDER BY rowid")
                .map_err(|e| e.to_string())?;
            let lignes: Vec<(String, Vec<u8>)> = st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| e.to_string())?
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?;
            drop(st);
            let mut ouverte = false;
            for (hash, octets) in lignes {
                if self.ouvrir_et_recevoir(&octets)?.is_some() {
                    self.db
                        .execute("DELETE FROM illisibles WHERE hash=?1", [&hash])
                        .map_err(|e| e.to_string())?;
                    ouverte = true;
                }
            }
            if !ouverte {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use crate::journal::Reception;

    /// Deux téléphones d'une entreprise sans nœud : Alice (responsable), Bob, Carl.
    fn equipe() -> (Journal, Journal, Journal, Vec<std::path::PathBuf>) {
        let (mut alice, da) = journal_vierge();
        alice.creer_entreprise("Mon entreprise", "Alice").unwrap();
        let inviter = |j: &mut Journal, code: &str| {
            let corps = json!({"code_hash": sha256_hex(code.as_bytes()), "role": "technicien", "expire": crate::journal::now_ms() + 3_600_000});
            j.emettre("invitation", corps).unwrap();
        };
        inviter(&mut alice, "BOB");
        inviter(&mut alice, "CARL");
        let cle = alice.cle_entreprise().unwrap().unwrap();
        let rejoindre = |code: &str, nom: &str| {
            let (mut j, d) = journal_vierge();
            j.attendre_entreprise(&alice.id_entreprise().unwrap().unwrap())
                .unwrap();
            j.adopter_cle(&cle).unwrap();
            passer(&alice, &mut j);
            j.adherer(code, nom).unwrap();
            (j, d)
        };
        let (mut bob, db) = rejoindre("BOB", "Bob");
        let (mut carl, dc) = rejoindre("CARL", "Carl");
        passer(&bob, &mut alice);
        passer(&carl, &mut alice);
        passer(&alice, &mut bob);
        passer(&alice, &mut carl);
        // Chacun dépose lui-même : Bob et Carl se connaissent par leurs propres enveloppes.
        passer(&carl, &mut bob);
        passer(&bob, &mut carl);
        (alice, bob, carl, vec![da, db, dc])
    }

    /// Tout ce que `de` a à déposer passe dans `vers`, par enveloppes.
    fn passer(de: &Journal, vers: &mut Journal) -> Vec<Reception> {
        de.a_deposer()
            .unwrap()
            .into_iter()
            .map(|(_, env)| vers.recevoir_enveloppe(&env).unwrap())
            .collect()
    }

    fn membre(j: &Journal, nom: &str) -> String {
        j.membres()
            .unwrap()
            .into_iter()
            .find(|m| m.1 == nom)
            .unwrap()
            .0
    }

    #[test]
    fn apres_un_retrait_le_retire_ne_lit_plus_la_suite() {
        let (mut alice, mut bob, mut carl, dossiers) = equipe();
        let carl_cle = membre(&alice, "Carl");
        let seq_max = 0;
        alice
            .emettre(
                "membre.exclusion",
                json!({"membre": carl_cle, "seq_max": seq_max, "apercu": "x"}),
            )
            .unwrap();
        alice.tourner_cle().unwrap();
        assert_eq!(alice.epoque_courante().unwrap(), 1);
        let canal = alice
            .emettre("canal.creation", json!({"client": "Secret"}))
            .unwrap();
        // Bob reçoit la rotation puis le chantier, scellé avec la nouvelle clé.
        passer(&alice, &mut bob);
        assert_eq!(bob.epoque_courante().unwrap(), 1);
        assert!(bob.charge_de(&canal).unwrap().is_some());
        // Carl ouvre la rotation (époque 0) mais pas le chantier.
        passer(&alice, &mut carl);
        assert_eq!(carl.epoque_courante().unwrap(), 0);
        assert!(carl.charge_de(&canal).unwrap().is_none());
        for d in dossiers {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn un_nouveau_venu_remonte_l_historique_par_les_trousseaux() {
        let (mut alice, _bob, _carl, mut dossiers) = equipe();
        let avant = alice
            .emettre("canal.creation", json!({"client": "Avant"}))
            .unwrap();
        alice.tourner_cle().unwrap();
        let milieu = alice
            .emettre("canal.creation", json!({"client": "Milieu"}))
            .unwrap();
        alice.tourner_cle().unwrap();
        let corps = json!({"code_hash": sha256_hex(b"DAN"), "role": "technicien", "expire": crate::journal::now_ms() + 3_600_000});
        alice.emettre("invitation", corps).unwrap();
        // Le lien porte la clé d'adresse et la clé courante (époque 2), pas la 1.
        let (mut dan, dd) = journal_vierge();
        dossiers.push(dd);
        dan.attendre_entreprise(&alice.id_entreprise().unwrap().unwrap())
            .unwrap();
        dan.adopter_cles(
            &alice.cle_adresse().unwrap().unwrap(),
            2,
            &alice.cle_entreprise().unwrap().unwrap(),
        )
        .unwrap();
        passer(&alice, &mut dan);
        dan.reessayer_en_attente().unwrap();
        assert!(dan.charge_de(&avant).unwrap().is_some());
        assert!(dan.charge_de(&milieu).unwrap().is_some());
        assert_eq!(dan.cles_de(1).unwrap().len(), 1, "clé 1 tirée du trousseau");
        for d in dossiers {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn rotation_reservee_aux_responsables_et_bien_formee() {
        let (alice, mut bob, _carl, dossiers) = equipe();
        assert!(bob.tourner_cle().is_err());
        assert!(admettre_boite_cle(&json!({"epoque": 0, "cles": {"a": "b"}})).is_err());
        assert!(admettre_boite_cle(&json!({"epoque": 1, "cles": {}})).is_err());
        let m = alice.cle_publique();
        assert!(admettre_boite_cle(&json!({"epoque": 1, "cles": {m.clone(): "zz"}})).is_err());
        assert!(admettre_boite_cle(&json!({"epoque": 1, "cles": {m: "ab12"}})).is_ok());
        for d in dossiers {
            std::fs::remove_dir_all(d).unwrap();
        }
    }
}
