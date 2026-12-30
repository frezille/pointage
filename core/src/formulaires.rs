//! Formulaires décrits en données (ADR 0022, lot B).
//!
//! Un modèle est un JSON `{ id, version, nom, champs }`. Le modèle fourni avec
//! l'installation est embarqué ici ; un futur éditeur apportera d'autres modèles
//! dans le même format, sans migration. Une réponse (`formulaire.reponse`) nomme
//! son modèle et sa version : elle se valide contre cette version-là. Un modèle
//! ou une version inconnus ne bloquent rien (étage 1 seulement, ADR 0003).

use serde_json::{Map, Value, json};

/// Modèles fournis, dans l'ordre d'affichage.
const FOURNIS: [&str; 1] = [include_str!("formulaires/rapport-intervention.json")];

/// Champs de texte court : longueur maximale, en caractères.
pub const MAX_TEXTE: usize = 200;
/// Champs de texte long : longueur maximale, en caractères.
pub const MAX_TEXTE_LONG: usize = 2000;
/// Longueur maximale du nom de la machine, comme un équipement (ADR 0019).
pub const MAX_MACHINE: usize = crate::equipements::MAX_CARACTERES;

/// Types de champs connus. `photos` et `signature` sont réservés : aucun modèle
/// fourni n'en porte encore (les fichiers d'un formulaire ne circulent pas).
#[cfg(test)]
const TYPES_CHAMPS: [&str; 6] = ["texte", "texte_long", "nombre", "choix", "cases", "date"];

/// Les modèles fournis, tels que l'appli les affiche.
pub fn modeles() -> Vec<Value> {
    FOURNIS
        .iter()
        .map(|s| serde_json::from_str(s).expect("modèle fourni invalide"))
        .collect()
}

/// Un modèle par son id et sa version (la dernière si `version` est absente).
pub fn modele(id: &str, version: Option<u32>) -> Option<Value> {
    modeles().into_iter().find(|m| {
        m["id"] == id && version.is_none_or(|v| m["version"].as_u64() == Some(u64::from(v)))
    })
}

fn texte(v: &Value, max: usize) -> Result<(), String> {
    let t = v.as_str().ok_or("formulaire : texte attendu")?;
    if t.chars().count() > max {
        return Err(format!("formulaire : texte de {max} caractères au plus"));
    }
    Ok(())
}

fn options(champ: &Value) -> Vec<&str> {
    champ["options"]
        .as_array()
        .map(|l| l.iter().filter_map(|o| o.as_str()).collect())
        .unwrap_or_default()
}

fn valider_valeur(champ: &Value, v: &Value) -> Result<(), String> {
    let nom = champ["libelle"].as_str().unwrap_or("champ");
    let r = match champ["type"].as_str().unwrap_or("") {
        "texte" => texte(v, MAX_TEXTE),
        "texte_long" => texte(v, MAX_TEXTE_LONG),
        "nombre" => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|_| ())
            .ok_or_else(|| "nombre attendu".to_string()),
        "choix" => match v.as_str() {
            Some(c) if options(champ).contains(&c) => Ok(()),
            _ => Err("choix hors de la liste".to_string()),
        },
        "cases" => {
            let ok = v.as_array().is_some_and(|l| {
                l.iter()
                    .all(|c| c.as_str().is_some_and(|c| options(champ).contains(&c)))
            });
            if ok {
                Ok(())
            } else {
                Err("cases hors de la liste".to_string())
            }
        }
        "date" => {
            let ok = v.as_str().is_some_and(|d| {
                d.len() == 10
                    && d.char_indices().all(|(i, c)| {
                        if i == 4 || i == 7 {
                            c == '-'
                        } else {
                            c.is_ascii_digit()
                        }
                    })
            });
            if ok {
                Ok(())
            } else {
                Err("date AAAA-MM-JJ attendue".to_string())
            }
        }
        autre => Err(format!("type de champ non géré : {autre}")),
    };
    r.map_err(|e| format!("{nom} : {e}"))
}

/// Contrôle d'une réponse (étage 2). `canal` et le chantier clos se vérifient
/// dans le journal. Un modèle ou une version inconnus passent (étage 1 seulement).
pub fn valider_reponse(corps: &Value) -> Result<(), String> {
    let id = corps["modele"].as_str().filter(|s| !s.is_empty());
    let Some(id) = id else {
        return Err("formulaire : modèle requis".into());
    };
    let Some(version) = corps["version"].as_u64() else {
        return Err("formulaire : version requise".into());
    };
    if let Some(m) = corps.get("machine")
        && texte(m, MAX_MACHINE).is_err()
    {
        return Err(format!(
            "formulaire : machine de {MAX_MACHINE} caractères au plus"
        ));
    }
    let valeurs = corps["valeurs"]
        .as_object()
        .ok_or("formulaire : valeurs attendues")?;
    let Some(m) = modele(id, u32::try_from(version).ok()) else {
        return Ok(());
    };
    let champs = m["champs"].as_array().cloned().unwrap_or_default();
    for k in valeurs.keys() {
        if !champs.iter().any(|c| c["id"] == k.as_str()) {
            return Err(format!("formulaire : champ inconnu « {k} »"));
        }
    }
    for c in &champs {
        let id = c["id"].as_str().unwrap_or("");
        match valeurs.get(id) {
            Some(v) => valider_valeur(c, v)?,
            None if c["obligatoire"] == true => {
                return Err(format!("{} : requis", c["libelle"].as_str().unwrap_or(id)));
            }
            None => {}
        }
    }
    Ok(())
}

/// Corps d'un `formulaire.reponse` prêt à émettre : contrôlé, avec l'aperçu lu
/// par les anciennes versions. Les valeurs vides (texte blanc, liste vide) sont écartées.
pub fn corps_reponse(
    canal: &str,
    modele_id: &str,
    machine: Option<&str>,
    valeurs: &Value,
) -> Result<Value, String> {
    let m = modele(modele_id, None).ok_or("formulaire : modèle inconnu")?;
    let mut propres = Map::new();
    for (k, v) in valeurs
        .as_object()
        .ok_or("formulaire : valeurs attendues")?
    {
        let vide = v.as_str().is_some_and(|t| t.trim().is_empty())
            || v.as_array().is_some_and(Vec::is_empty)
            || v.is_null();
        if !vide {
            propres.insert(k.clone(), v.clone());
        }
    }
    let machine = machine.map(str::trim).filter(|s| !s.is_empty());
    let mut corps = json!({
        "canal": canal, "modele": modele_id, "version": m["version"],
        "valeurs": propres,
    });
    if let Some(mc) = machine {
        corps["machine"] = json!(mc);
    }
    valider_reponse(&corps)?;
    let nom = m["nom"].as_str().unwrap_or("Formulaire");
    let premier = m["champs"]
        .as_array()
        .and_then(|l| l.iter().find(|c| c["type"] == "choix"))
        .and_then(|c| corps["valeurs"][c["id"].as_str().unwrap_or("")].as_str())
        .map(String::from);
    let apercu: String = [Some(nom.to_string()), premier, machine.map(String::from)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
        .chars()
        .take(200)
        .collect();
    corps["apercu"] = json!(apercu);
    Ok(corps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valeurs() -> Value {
        json!({"type":"Dépannage","remise_en_route":"À revoir"})
    }

    #[test]
    fn le_modele_fourni_est_lisible_et_ses_types_sont_connus() {
        let m = modele("rapport-intervention", None).unwrap();
        assert_eq!(m["version"], 1);
        for c in m["champs"].as_array().unwrap() {
            assert!(TYPES_CHAMPS.contains(&c["type"].as_str().unwrap()));
        }
        assert!(modele("rapport-intervention", Some(2)).is_none());
    }

    #[test]
    fn reponse_complete_avec_apercu() {
        let c = corps_reponse(
            "c1",
            "rapport-intervention",
            Some(" Presse P3 "),
            &valeurs(),
        )
        .unwrap();
        assert_eq!(c["machine"], "Presse P3");
        assert_eq!(
            c["apercu"],
            "Rapport d'intervention · Dépannage · Presse P3"
        );
    }

    #[test]
    fn champ_obligatoire_manquant_refuse() {
        let e = corps_reponse(
            "c1",
            "rapport-intervention",
            None,
            &json!({"type":"Préventif"}),
        )
        .unwrap_err();
        assert!(e.contains("Remise en route"));
    }

    #[test]
    fn valeurs_hors_modele_refusees() {
        let mut v = valeurs();
        v["type"] = json!("Autre");
        assert!(corps_reponse("c1", "rapport-intervention", None, &v).is_err());
        let mut v = valeurs();
        v["compteur"] = json!("beaucoup");
        assert!(corps_reponse("c1", "rapport-intervention", None, &v).is_err());
        let mut v = valeurs();
        v["controles"] = json!(["Inventée"]);
        assert!(corps_reponse("c1", "rapport-intervention", None, &v).is_err());
        let mut v = valeurs();
        v["inconnu"] = json!("x");
        assert!(corps_reponse("c1", "rapport-intervention", None, &v).is_err());
    }

    #[test]
    fn valeurs_vides_ecartees() {
        let mut v = valeurs();
        v["travaux"] = json!("   ");
        v["controles"] = json!([]);
        let c = corps_reponse("c1", "rapport-intervention", None, &v).unwrap();
        assert!(c["valeurs"].get("travaux").is_none() && c["valeurs"].get("controles").is_none());
    }

    #[test]
    fn modele_ou_version_inconnus_passent_l_etage_un() {
        let futur = json!({"canal":"c","modele":"autre","version":3,"valeurs":{"x":1}});
        assert!(valider_reponse(&futur).is_ok());
        let v9 = json!({"canal":"c","modele":"rapport-intervention","version":9,"valeurs":{}});
        assert!(valider_reponse(&v9).is_ok());
        assert!(valider_reponse(&json!({"canal":"c","version":1,"valeurs":{}})).is_err());
    }
}
