//! Calcul des heures à partir des journées saisies à la main (`pointage.journee`,
//! ADR 0003). Les faits seulement : la qualification paie se fait à l'export.
//! Calcul des journées effectives, partagé par l'appli Android et la console du nœud.

use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq)]
pub struct Journee {
    pub hash: String,
    pub auteur: String,
    pub canal: String,
    pub jour: String,
    pub depart: i64,
    pub lieu_depart: String,
    pub retour: i64,
    pub lieu_retour: String,
    pub trajet_aller_min: i64,
    pub trajet_retour_min: i64,
    pub pause_min: i64,
    pub corrige: bool,
    pub motifs: Vec<String>,
    /// Pointage brouillon pas encore rattaché (ADR 0018) : `canal` est vide.
    pub brouillon: bool,
    pub note: String,
}

impl Journee {
    fn depuis(hash: &str, auteur: &Value, c: &Value) -> Option<Self> {
        Some(Self {
            hash: hash.to_string(),
            auteur: auteur.as_str()?.to_string(),
            canal: c["canal"].as_str().unwrap_or("").to_string(),
            jour: c["jour"].as_str()?.to_string(),
            depart: c["depart"]["heure"].as_i64()?,
            lieu_depart: c["depart"]["lieu"].as_str()?.to_string(),
            retour: c["retour"]["heure"].as_i64()?,
            lieu_retour: c["retour"]["lieu"].as_str()?.to_string(),
            trajet_aller_min: c["trajet_aller_min"].as_i64()?,
            trajet_retour_min: c["trajet_retour_min"].as_i64()?,
            pause_min: c["pause_min"].as_i64()?,
            corrige: false,
            motifs: vec![],
            brouillon: c.get("canal").is_none(),
            note: c["note"].as_str().unwrap_or("").to_string(),
        })
    }

    pub fn amplitude_min(&self) -> i64 {
        (self.retour - self.depart) / 60_000
    }

    /// Corps de la `pointage.journee` qui rattache ce brouillon à `canal` :
    /// mêmes horaires, le chantier en plus, et le renvoi au brouillon.
    pub fn corps_rattachement(&self, canal: &str) -> Value {
        let s = self.sur_site_min();
        let mut c = json!({
            "canal": canal, "brouillon": self.hash, "jour": self.jour,
            "depart": {"heure": self.depart, "lieu": self.lieu_depart},
            "retour": {"heure": self.retour, "lieu": self.lieu_retour},
            "trajet_aller_min": self.trajet_aller_min,
            "trajet_retour_min": self.trajet_retour_min,
            "pause_min": self.pause_min,
            "apercu": format!("Pointage {}h{:02} sur site", s / 60, s % 60),
        });
        if !self.note.is_empty() {
            c["note"] = json!(self.note);
        }
        c
    }

    /// Total des heures : retour − départ − pause. Tous les trajets (dépôt,
    /// domicile, autres) y sont compris ; seule la pause est déduite. Jamais
    /// saisi, toujours calculé : total = sur site + trajets.
    pub fn total_min(&self) -> i64 {
        self.amplitude_min() - self.pause_min
    }

    /// Temps sur site : jamais saisi, toujours calculé. Les trajets en sont déduits.
    pub fn sur_site_min(&self) -> i64 {
        self.amplitude_min() - self.trajet_aller_min - self.trajet_retour_min - self.pause_min
    }
}

/// Journées d'un auteur (ou de tous), corrections appliquées (remplace ou
/// annule), par départ. `evs` : événements décodés, dans l'ordre du journal.
/// Les brouillons ouverts y figurent (`brouillon`) : ils comptent dans les heures.
pub fn journees_effectives(evs: &[Value], auteur: Option<&str>) -> Vec<Journee> {
    let mut liste: Vec<(Journee, bool)> = vec![];
    for e in evs {
        let hash = e["hash"].as_str().unwrap_or("");
        let c = &e["corps"];
        let sien = auteur.is_none_or(|a| e["auteur"] == a);
        match e["type"].as_str() {
            Some("pointage.journee") if sien => {
                // Le rattachement remplace le brouillon par cette journée.
                if let Some(b) = c["brouillon"].as_str() {
                    fermer(&mut liste, b);
                }
                if let Some(j) = Journee::depuis(hash, &e["auteur"], c) {
                    liste.push((j, false));
                }
            }
            Some("pointage.brouillon") if sien => match c["remplace"].as_str() {
                None => {
                    if let Some(j) = Journee::depuis(hash, &e["auteur"], c) {
                        liste.push((j, false));
                    }
                }
                Some(orig) if c["annule"] == true => fermer(&mut liste, orig),
                Some(orig) => {
                    let Some((j, _)) = liste
                        .iter_mut()
                        .find(|(j, _)| j.brouillon && j.hash == orig)
                    else {
                        continue;
                    };
                    if let Some(r) = Journee::depuis(orig, &e["auteur"], c) {
                        *j = r;
                    }
                }
            },
            Some("correction") => {
                let Some((j, annulee)) = liste
                    .iter_mut()
                    .find(|(j, _)| !j.brouillon && c["ref"] == j.hash.as_str())
                else {
                    continue;
                };
                // Seule la correction d'un autre auteur (un responsable) marque
                // la journée : le technicien qui rectifie son propre pointage
                // ne la signale pas comme corrigée.
                let marquer = e["auteur"] != j.auteur.as_str();
                if marquer {
                    j.corrige = true;
                    j.motifs.push(c["motif"].as_str().unwrap_or("").to_string());
                }
                if c["annule"] == true {
                    *annulee = true;
                } else if let Some(mut r) =
                    Journee::depuis(&j.hash, &json!(j.auteur), &c["remplace"])
                {
                    r.corrige = marquer || j.corrige;
                    r.motifs = std::mem::take(&mut j.motifs);
                    *j = r;
                }
            }
            _ => {}
        }
    }
    let mut out: Vec<Journee> = liste
        .into_iter()
        .filter(|(_, a)| !a)
        .map(|(j, _)| j)
        .collect();
    out.sort_by_key(|j| j.depart);
    out
}

/// Retire un brouillon de la liste : rattaché ou supprimé.
fn fermer(liste: &mut [(Journee, bool)], brouillon: &str) {
    for (j, ferme) in liste.iter_mut() {
        if j.brouillon && j.hash == brouillon {
            *ferme = true;
        }
    }
}

/// Totaux en minutes. Un trajet est qualifié par son lieu : domicile (pas du
/// travail effectif, L3121-4), atelier (travail effectif), autre (à qualifier).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Totaux {
    /// Total des heures, trajets compris, pauses déduites (`total_min`).
    pub total: i64,
    pub sur_site: i64,
    pub pause: i64,
    pub trajet_atelier: i64,
    pub trajet_domicile: i64,
    pub trajet_autre: i64,
}

pub fn totaux<'a>(journees: impl IntoIterator<Item = &'a Journee>) -> Totaux {
    let mut t = Totaux::default();
    for j in journees {
        t.total += j.total_min();
        t.sur_site += j.sur_site_min();
        t.pause += j.pause_min;
        for (lieu, min) in [
            (&j.lieu_depart, j.trajet_aller_min),
            (&j.lieu_retour, j.trajet_retour_min),
        ] {
            match lieu.as_str() {
                "domicile" => t.trajet_domicile += min,
                "atelier" => t.trajet_atelier += min,
                _ => t.trajet_autre += min,
            }
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_797_000_000_000;
    #[allow(clippy::too_many_arguments)]
    fn journee(
        hash: &str,
        jour: &str,
        dep: i64,
        ret: i64,
        a: i64,
        r: i64,
        p: i64,
        lieu: &str,
    ) -> Value {
        json!({"hash":hash,"auteur":"Q","type":"pointage.journee","corps":{"canal":"A","jour":jour,
            "depart":{"heure":dep,"lieu":lieu},"retour":{"heure":ret,"lieu":lieu},
            "trajet_aller_min":a,"trajet_retour_min":r,"pause_min":p}})
    }

    #[test]
    fn journees_corrigees_annulees_et_totaux() {
        let m = 60_000;
        let mut evs = vec![
            journee("j1", "2026-12-10", T0, T0 + 585 * m, 45, 50, 45, "atelier"),
            journee("j2", "2026-12-11", T0, T0 + 585 * m, 55, 55, 45, "domicile"),
            journee("j3", "2026-12-12", T0, T0 + 240 * m, 30, 30, 0, "atelier"),
            journee("j4", "2026-12-12", T0, T0 + 240 * m, 30, 30, 0, "atelier"),
        ];
        evs[3]["auteur"] = json!("autre");
        let mut remplace = evs[1]["corps"].clone();
        remplace["trajet_retour_min"] = json!(40);
        evs.push(json!({"hash":"c1","auteur":"R","type":"correction","corps":{"ref":"j2","motif":"trajet","remplace":remplace}}));
        evs.push(json!({"hash":"c2","auteur":"Q","type":"correction","corps":{"ref":"j3","motif":"doublon","annule":true}}));

        let js = journees_effectives(&evs, Some("Q"));
        assert_eq!(journees_effectives(&evs, None).len(), 3);
        assert_eq!(js.len(), 2, "annulée et autre auteur retirées");
        assert_eq!(js[0].sur_site_min(), 445);
        // Total = sur site + trajets (45 + 50), la pause déjà retirée.
        assert_eq!(js[0].total_min(), 445 + 95);
        assert_eq!(js[0].total_min(), js[0].amplitude_min() - js[0].pause_min);
        assert!(js[1].corrige && js[1].trajet_retour_min == 40 && js[1].motifs == ["trajet"]);
        let t = totaux(&js);
        assert_eq!(
            t,
            Totaux {
                total: 540 + 540,
                sur_site: 445 + 445,
                pause: 90,
                trajet_atelier: 95,
                trajet_domicile: 95,
                trajet_autre: 0
            }
        );
    }

    #[test]
    fn total_sans_pause_et_trajets_autres() {
        let m = 60_000;
        let evs = vec![journee(
            "j1",
            "2026-12-10",
            T0,
            T0 + 480 * m,
            20,
            35,
            0,
            "autre",
        )];
        let js = journees_effectives(&evs, Some("Q"));
        let t = totaux(&js);
        assert_eq!(
            (t.total, t.sur_site, t.pause, t.trajet_autre),
            (480, 425, 0, 55)
        );
        assert_eq!(t.total, t.sur_site + t.trajet_autre);
    }

    #[test]
    fn auto_correction_appliquee_sans_marque() {
        let m = 60_000;
        let mut evs = vec![journee(
            "j1",
            "2026-12-10",
            T0,
            T0 + 585 * m,
            45,
            50,
            45,
            "atelier",
        )];
        let mut remplace = evs[0]["corps"].clone();
        remplace["trajet_retour_min"] = json!(40);
        evs.push(json!({"hash":"c1","auteur":"Q","type":"correction","corps":{"ref":"j1","motif":"oubli","remplace":remplace}}));
        let js = journees_effectives(&evs, Some("Q"));
        assert_eq!(js[0].trajet_retour_min, 40);
        assert!(!js[0].corrige && js[0].motifs.is_empty());
    }

    #[test]
    fn brouillons_comptes_modifies_supprimes_puis_rattaches() {
        let m = 60_000;
        let brouillon = |hash: &str, jour: &str| {
            let mut e = journee(hash, jour, T0, T0 + 510 * m, 30, 30, 45, "atelier");
            e["type"] = json!("pointage.brouillon");
            e["corps"].as_object_mut().unwrap().remove("canal");
            e["corps"]["note"] = json!("client à confirmer");
            e
        };
        let mut evs = vec![
            brouillon("b1", "2026-12-16"),
            brouillon("b2", "2026-12-17"),
            brouillon("b3", "2026-12-18"),
        ];
        let js = journees_effectives(&evs, Some("Q"));
        assert_eq!(js.len(), 3);
        assert!(js[0].brouillon && js[0].canal.is_empty() && js[0].note == "client à confirmer");

        // b1 modifié (pause 30), b2 supprimé, b3 rattaché par une journée.
        let mut modif = brouillon("b1m", "2026-12-16");
        modif["corps"]["remplace"] = json!("b1");
        modif["corps"]["pause_min"] = json!(30);
        evs.push(modif);
        evs.push(json!({"hash":"b2a","auteur":"Q","type":"pointage.brouillon","corps":{"remplace":"b2","annule":true}}));
        let mut r = journee("j3", "2026-12-18", T0, T0 + 510 * m, 30, 30, 45, "atelier");
        r["corps"]["brouillon"] = json!("b3");
        evs.push(r);
        // Une correction ne vise jamais un brouillon.
        evs.push(json!({"hash":"c1","auteur":"Q","type":"correction","corps":{"ref":"b1","motif":"x","annule":true}}));

        let js = journees_effectives(&evs, Some("Q"));
        assert_eq!(js.len(), 2);
        let b1 = js.iter().find(|j| j.brouillon).unwrap();
        assert_eq!((b1.hash.as_str(), b1.pause_min), ("b1", 30));
        let j3 = js.iter().find(|j| !j.brouillon).unwrap();
        assert_eq!((j3.hash.as_str(), j3.canal.as_str()), ("j3", "A"));
        assert_eq!(totaux(&js).sur_site, 2 * 510 - 60 - 60 - 30 - 45);
        // Brouillons compris : total = amplitude − pauses = sur site + trajets.
        let t = totaux(&js);
        assert_eq!(t.total, 2 * 510 - 30 - 45);
        assert_eq!(
            t.total,
            t.sur_site + t.trajet_atelier + t.trajet_domicile + t.trajet_autre
        );
        let c = b1.corps_rattachement("A");
        assert_eq!(
            (c["brouillon"].as_str(), c["canal"].as_str()),
            (Some("b1"), Some("A"))
        );
        let r = Journee::depuis("x", &json!("Q"), &c).unwrap();
        assert!(!r.brouillon && r.sur_site_min() == b1.sur_site_min());
    }
}
