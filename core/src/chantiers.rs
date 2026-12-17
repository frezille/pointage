//! Fiche d'un chantier : client, motif et équipements tels qu'ils sont
//! aujourd'hui, création et corrections appliquées (ADR 0019, ADR 0020).
//!
//! Rien ne s'efface : `canal.modification` corrige le client ou le motif, la
//! dernière correction du journal l'emporte. L'appli n'affiche que cette fiche.

use crate::equipements;
use serde_json::{Value, json};
use std::collections::HashMap;

/// Longueur maximale d'un client ou d'un motif corrigé, en caractères.
pub const MAX_CARACTERES: usize = 200;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fiche {
    pub client: String,
    pub motif: String,
    pub equipements: Vec<String>,
}

/// Fiches de tous les chantiers (hash du `canal.creation` → fiche), dans l'ordre du journal.
pub fn fiches(evs: &[Value]) -> HashMap<String, Fiche> {
    let mut eqs = equipements::par_chantier(evs);
    let mut m: HashMap<String, Fiche> = HashMap::new();
    for e in evs {
        let c = &e["corps"];
        match e["type"].as_str() {
            Some("canal.creation") => {
                let h = e["hash"].as_str().unwrap_or("").to_string();
                let equipements = eqs.remove(&h).unwrap_or_default();
                m.insert(
                    h,
                    Fiche {
                        client: texte(&c["client"]),
                        motif: texte(&c["motif"]),
                        equipements,
                    },
                );
            }
            Some("canal.modification") => {
                if let Some(f) = m.get_mut(c["canal"].as_str().unwrap_or("")) {
                    if c["client"].is_string() {
                        f.client = texte(&c["client"]);
                    }
                    if c["motif"].is_string() {
                        f.motif = texte(&c["motif"]);
                    }
                }
            }
            _ => {}
        }
    }
    m
}

fn texte(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

/// Client effectif d'un chantier, corrections comprises.
pub fn client_de(evs: &[Value], canal: &str) -> String {
    fiches(evs)
        .remove(canal)
        .map(|f| f.client)
        .unwrap_or_default()
}

/// Clients connus, sans doublon (casse et accents ignorés), le plus récent d'abord.
pub fn clients_connus(evs: &[Value]) -> Vec<String> {
    let f = fiches(evs);
    let mut vus = vec![];
    let mut l = vec![];
    for e in evs.iter().rev() {
        if e["type"] != "canal.creation" {
            continue;
        }
        if let Some(x) = f.get(e["hash"].as_str().unwrap_or("")) {
            let k = equipements::cle(&x.client);
            if !k.is_empty() && !vus.contains(&k) {
                vus.push(k);
                l.push(x.client.clone());
            }
        }
    }
    l
}

/// Contrôle d'une correction (étage 2) : au moins un champ ; un client non vide
/// et seulement par un responsable ; un motif peut être vidé.
pub fn valider_modification(corps: &Value, responsable: bool) -> Result<(), String> {
    let client = corps.get("client");
    let motif = corps.get("motif");
    if client.is_none() && motif.is_none() {
        return Err("modification : client ou motif attendu".into());
    }
    if let Some(c) = client {
        if !responsable {
            return Err("modification : seul un responsable corrige le client".into());
        }
        let t = c.as_str().map(str::trim).unwrap_or("");
        if t.is_empty() || t.chars().count() > MAX_CARACTERES {
            return Err("modification : client de 1 à 200 caractères".into());
        }
    }
    if let Some(m) = motif
        && m.as_str()
            .map(|t| t.trim().chars().count() > MAX_CARACTERES)
            .unwrap_or(true)
    {
        return Err("modification : motif de 200 caractères au plus".into());
    }
    Ok(())
}

/// Corps d'un `canal.modification` : seuls les champs qui changent, et l'aperçu
/// lu par les anciennes versions.
pub fn corps_modification(canal: &str, client: Option<&str>, motif: Option<&str>) -> Value {
    let mut c = json!({ "canal": canal });
    let mut morceaux = vec![];
    if let Some(x) = client {
        c["client"] = json!(x.trim());
        morceaux.push(format!("client {}", x.trim()));
    }
    if let Some(x) = motif {
        c["motif"] = json!(x.trim());
        let m = if x.trim().is_empty() {
            "aucun"
        } else {
            x.trim()
        };
        morceaux.push(format!("motif {m}"));
    }
    let apercu: String = format!("Chantier corrigé : {}", morceaux.join(", "))
        .chars()
        .take(200)
        .collect();
    c["apercu"] = json!(apercu);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(type_: &str, hash: &str, corps: Value) -> Value {
        json!({"type":type_,"hash":hash,"corps":corps})
    }

    #[test]
    fn la_derniere_correction_l_emporte() {
        let evs = vec![
            ev(
                "canal.creation",
                "c1",
                json!({"client":"interep","motif":"Modification PINETTE","equipement":"P2"}),
            ),
            ev(
                "canal.modification",
                "m1",
                corps_modification("c1", None, Some("Maintenance")),
            ),
            ev(
                "canal.modification",
                "m2",
                corps_modification("c1", Some("Interep"), None),
            ),
            ev(
                "canal.modification",
                "m3",
                corps_modification("inconnu", Some("X"), None),
            ),
        ];
        let f = &fiches(&evs)["c1"];
        assert_eq!(f.client, "Interep");
        assert_eq!(f.motif, "Maintenance");
        assert_eq!(f.equipements, vec!["P2"]);
    }

    #[test]
    fn clients_connus_corriges_sans_doublon() {
        let evs = vec![
            ev("canal.creation", "c1", json!({"client":"interep"})),
            ev("canal.creation", "c2", json!({"client":"Fonderie"})),
            ev("canal.creation", "c3", json!({"client":"Intérep"})),
            ev(
                "canal.modification",
                "m",
                corps_modification("c2", Some("Fonderie Nord"), None),
            ),
        ];
        assert_eq!(clients_connus(&evs), vec!["Intérep", "Fonderie Nord"]);
        assert_eq!(client_de(&evs, "c2"), "Fonderie Nord");
    }

    #[test]
    fn validation_des_droits_et_des_champs() {
        assert!(valider_modification(&json!({"canal":"c","motif":"x"}), false).is_ok());
        assert!(valider_modification(&json!({"canal":"c","motif":""}), false).is_ok());
        assert!(valider_modification(&json!({"canal":"c","client":"A"}), false).is_err());
        assert!(valider_modification(&json!({"canal":"c","client":"A"}), true).is_ok());
        assert!(valider_modification(&json!({"canal":"c","client":" "}), true).is_err());
        assert!(valider_modification(&json!({"canal":"c"}), true).is_err());
        assert!(valider_modification(&json!({"canal":"c","motif":"x".repeat(201)}), true).is_err());
    }

    #[test]
    fn apercu_pour_les_anciennes_versions() {
        let c = corps_modification("c", Some(" A "), Some(""));
        assert_eq!(c["client"], "A");
        assert_eq!(c["apercu"], "Chantier corrigé : client A, motif aucun");
        assert!(
            corps_modification("c", None, Some("M"))
                .get("client")
                .is_none()
        );
    }
}
