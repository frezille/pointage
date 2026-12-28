//! Équipements d'un chantier, en étiquettes (ADR 0019).
//!
//! Un chantier porte une liste `equipements` dans son `canal.creation`, et
//! `canal.equipement` en ajoute en cours de route. Un ancien chantier n'a que le
//! texte `equipement` : il compte pour une étiquette, sans découpage. Il n'y a
//! pas de catalogue : les équipements connus d'un client se déduisent de ses
//! chantiers. Deux noms ne diffèrent pas par la casse, les accents ou les espaces.

use serde_json::{Value, json};
use std::collections::HashMap;

/// Étiquettes au plus par événement (création ou ajout).
pub const MAX_PAR_EVENEMENT: usize = 10;
/// Longueur maximale d'un nom d'équipement, en caractères.
pub const MAX_CARACTERES: usize = 80;

/// Forme de comparaison : minuscules, sans accents, espaces réduits.
pub fn cle(nom: &str) -> String {
    let mut s = String::with_capacity(nom.len());
    for c in nom.split_whitespace().flat_map(|m| m.chars().chain([' '])) {
        for m in c.to_lowercase() {
            s.push(sans_accent(m));
        }
    }
    s.pop();
    s
}

fn sans_accent(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' | 'ì' => 'i',
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ÿ' | 'ý' => 'y',
        'ç' => 'c',
        'ñ' => 'n',
        _ => c,
    }
}

/// Nom tel qu'il est stocké : espaces réduits, sans virgule (elle sépare à la saisie).
fn propre(nom: &str) -> String {
    nom.replace(',', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Contrôle d'une liste reçue : 1 à 10 noms, chacun de 1 à 80 caractères,
/// sans doublon au sens de `cle`. Sert à l'admission (étage 2).
pub fn valider(v: &Value) -> Result<Vec<String>, String> {
    let l = v.as_array().ok_or("équipements : liste attendue")?;
    if l.is_empty() || l.len() > MAX_PAR_EVENEMENT {
        return Err(format!(
            "équipements : 1 à {MAX_PAR_EVENEMENT} noms par événement"
        ));
    }
    let mut vus = vec![];
    for n in l {
        let n = n.as_str().map(str::trim).unwrap_or("");
        if n.is_empty() || n.chars().count() > MAX_CARACTERES {
            return Err(format!(
                "équipement : nom de 1 à {MAX_CARACTERES} caractères"
            ));
        }
        let k = cle(n);
        if vus.contains(&k) {
            return Err("équipements : nom en double".into());
        }
        vus.push(k);
    }
    Ok(l.iter()
        .map(|n| n.as_str().unwrap_or("").trim().to_string())
        .collect())
}

/// Étiquettes portées par une création de chantier : la liste si elle est là,
/// sinon l'ancien texte en une seule étiquette (vide : aucune).
pub fn de_la_creation(corps: &Value) -> Vec<String> {
    if let Some(l) = corps["equipements"].as_array() {
        return l
            .iter()
            .filter_map(|n| n.as_str())
            .map(propre)
            .filter(|n| !n.is_empty())
            .collect();
    }
    let ancien = propre(corps["equipement"].as_str().unwrap_or(""));
    if ancien.is_empty() {
        vec![]
    } else {
        vec![ancien]
    }
}

/// Ajoute `nouveaux` à `liste` sans doublon (au sens de `cle`).
fn fusionner(liste: &mut Vec<String>, nouveaux: impl IntoIterator<Item = String>) {
    for n in nouveaux {
        if !n.is_empty() && !liste.iter().any(|x| cle(x) == cle(&n)) {
            liste.push(n);
        }
    }
}

/// Équipements de chaque chantier (hash du `canal.creation` → noms), créations
/// puis ajouts dans l'ordre du journal.
pub fn par_chantier(evs: &[Value]) -> HashMap<String, Vec<String>> {
    let mut m: HashMap<String, Vec<String>> = HashMap::new();
    for e in evs {
        match e["type"].as_str() {
            Some("canal.creation") => {
                let h = e["hash"].as_str().unwrap_or("").to_string();
                m.insert(h, de_la_creation(&e["corps"]));
            }
            Some("canal.equipement") => {
                let canal = e["corps"]["canal"].as_str().unwrap_or("");
                if let Some(l) = m.get_mut(canal) {
                    let ajout = e["corps"]["ajoute"].as_array().cloned().unwrap_or_default();
                    fusionner(l, ajout.iter().filter_map(|n| n.as_str()).map(propre));
                }
            }
            _ => {}
        }
    }
    m
}

/// Un équipement connu chez un client, avec le nombre de ses chantiers qui le portent.
#[derive(Debug, Clone, PartialEq)]
pub struct Connu {
    pub nom: String,
    pub chantiers: u32,
}

/// Équipements connus chez `client` (comparé au sens de `cle`) : les plus
/// fréquents d'abord, puis les plus récents. L'orthographe gardée est la plus récente.
pub fn connus_du_client(evs: &[Value], client: &str) -> Vec<Connu> {
    let k_client = cle(client);
    if k_client.is_empty() {
        return vec![];
    }
    // Client corrigé compris (ADR 0020) : une faute de frappe réparée rejoint le bon client.
    let fiches = crate::chantiers::fiches(evs);
    // clé → (nom, nombre de chantiers, rang du dernier chantier)
    let mut m: HashMap<String, (String, u32, usize)> = HashMap::new();
    for (rang, e) in evs.iter().enumerate() {
        let Some(f) = fiches.get(e["hash"].as_str().unwrap_or("")) else {
            continue;
        };
        if e["type"] != "canal.creation" || cle(&f.client) != k_client {
            continue;
        }
        let noms = f.equipements.clone();
        for n in noms {
            let x = m.entry(cle(&n)).or_insert((n.clone(), 0, rang));
            x.0 = n;
            x.1 += 1;
            x.2 = rang;
        }
    }
    let mut l: Vec<_> = m.into_values().collect();
    l.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
    l.into_iter()
        .map(|(nom, chantiers, _)| Connu { nom, chantiers })
        .collect()
}

/// Ce que l'écran propose pendant la saisie.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestions {
    /// Équipements du client qui contiennent la saisie, hors ceux déjà choisis.
    pub connus: Vec<Connu>,
    /// La saisie elle-même, si elle ne correspond à aucun équipement du client
    /// ni à une étiquette déjà choisie : elle deviendra une étiquette nouvelle.
    pub nouveau: Option<String>,
}

/// Suggestions pour `saisie` chez `client`, seulement ses équipements (choix du 17 déc.).
pub fn suggestions(evs: &[Value], client: &str, saisie: &str, deja: &[String]) -> Suggestions {
    let s = propre(saisie);
    let k = cle(&s);
    if k.is_empty() {
        return Suggestions {
            connus: vec![],
            nouveau: None,
        };
    }
    let pris: Vec<String> = deja.iter().map(|d| cle(d)).collect();
    let tous = connus_du_client(evs, client);
    let existe = tous.iter().any(|c| cle(&c.nom) == k) || pris.contains(&k);
    let connus = tous
        .into_iter()
        .filter(|c| cle(&c.nom).contains(&k) && !pris.contains(&cle(&c.nom)))
        .take(6)
        .collect();
    let nouveau = (!existe).then(|| s.chars().take(MAX_CARACTERES).collect());
    Suggestions { connus, nouveau }
}

/// Liste d'étiquettes après l'ajout de `saisie` : nom nettoyé, orthographe d'un
/// équipement connu du client si c'est le même, rien si déjà présent ou liste pleine.
pub fn ajouter(evs: &[Value], client: &str, liste: &[String], saisie: &str) -> Vec<String> {
    let mut l = liste.to_vec();
    let s: String = propre(saisie).chars().take(MAX_CARACTERES).collect();
    if s.is_empty() || l.len() >= MAX_PAR_EVENEMENT {
        return l;
    }
    let nom = connus_du_client(evs, client)
        .into_iter()
        .find(|c| cle(&c.nom) == cle(&s))
        .map(|c| c.nom)
        .unwrap_or(s);
    fusionner(&mut l, [nom]);
    l
}

/// Corps d'un `canal.creation`. `equipement` (texte joint) reste pour les
/// versions qui ne lisent pas encore la liste.
pub fn corps_creation(client: &str, equipements: &[String], motif: &str) -> Value {
    let noms: Vec<String> = equipements
        .iter()
        .map(|n| propre(n))
        .filter(|n| !n.is_empty())
        .collect();
    let mut c = json!({
        "client": client.trim(),
        "equipement": noms.join(" · "),
        "motif": motif.trim(),
    });
    if !noms.is_empty() {
        c["equipements"] = json!(noms);
    }
    c
}

/// Corps d'un `canal.equipement`, avec l'aperçu lu par les anciennes versions.
pub fn corps_ajout(canal: &str, noms: &[String]) -> Value {
    let noms: Vec<String> = noms
        .iter()
        .map(|n| propre(n))
        .filter(|n| !n.is_empty())
        .collect();
    let mot = if noms.len() > 1 {
        "Équipements ajoutés"
    } else {
        "Équipement ajouté"
    };
    let apercu: String = format!("{mot} : {}", noms.join(", "))
        .chars()
        .take(200)
        .collect();
    json!({"canal": canal, "ajoute": noms, "apercu": apercu})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creation(h: &str, corps: Value) -> Value {
        json!({"type":"canal.creation","hash":h,"corps":corps})
    }

    #[test]
    fn cle_ignore_casse_accents_espaces() {
        assert_eq!(cle("  Dégrilleur   Nord "), "degrilleur nord");
        assert_eq!(cle("POMPE p2"), cle("pompe P2"));
    }

    #[test]
    fn ancien_chantier_une_etiquette_sans_decoupage() {
        assert_eq!(
            de_la_creation(&json!({"client":"A","equipement":"Pompe P2 et armoire, TGBT"})),
            vec![
                "Pompe P2 et armoire  TGBT"
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            ]
        );
        assert!(de_la_creation(&json!({"client":"A","equipement":"  "})).is_empty());
        assert!(de_la_creation(&json!({"client":"A"})).is_empty());
    }

    #[test]
    fn la_liste_prime_sur_le_texte() {
        let c = corps_creation("A", &["Pompe P2".into(), "Armoire".into()], "Dépannage");
        assert_eq!(c["equipement"], "Pompe P2 · Armoire");
        assert_eq!(de_la_creation(&c), vec!["Pompe P2", "Armoire"]);
        assert!(corps_creation("A", &[], "").get("equipements").is_none());
    }

    #[test]
    fn ajouts_en_cours_sans_doublon() {
        let evs = vec![
            creation("c1", corps_creation("A", &["Pompe P2".into()], "")),
            json!({"type":"canal.equipement","corps":corps_ajout("c1", &["pompe p2".into(), "Armoire".into()])}),
            json!({"type":"canal.equipement","corps":corps_ajout("inconnu", &["X".into()])}),
        ];
        assert_eq!(par_chantier(&evs)["c1"], vec!["Pompe P2", "Armoire"]);
    }

    #[test]
    fn suggestions_du_seul_client() {
        let evs = vec![
            creation("c1", json!({"client":"Station","equipement":"Pompe P1"})),
            creation(
                "c2",
                corps_creation("station", &["Pompe P2".into(), "Armoire".into()], ""),
            ),
            creation("c3", corps_creation("Station", &["pompe p2".into()], "")),
            creation("c4", corps_creation("Fonderie", &["Pompe F".into()], "")),
        ];
        let s = suggestions(&evs, "Station", "pom", &[]);
        let noms: Vec<_> = s.connus.iter().map(|c| c.nom.as_str()).collect();
        assert_eq!(
            noms,
            vec!["pompe p2", "Pompe P1"],
            "fréquent d'abord, jamais l'autre client"
        );
        assert_eq!(s.connus[0].chantiers, 2);
        assert_eq!(s.nouveau.as_deref(), Some("pom"));
        let s = suggestions(&evs, "Station", "POMPE P1", &[]);
        assert_eq!(s.nouveau, None, "existe déjà chez le client");
        let s = suggestions(&evs, "Station", "pompe", &["Pompe P1".into()]);
        assert_eq!(s.connus.len(), 1, "déjà choisie : plus proposée");
        let s = suggestions(&evs, "Fonderie", "pompe", &[]);
        assert_eq!(s.connus.len(), 1);
    }

    #[test]
    fn ajouter_reprend_l_orthographe_connue() {
        let evs = vec![creation(
            "c1",
            json!({"client":"A","equipement":"Dégrilleur"}),
        )];
        let l = ajouter(&evs, "A", &[], " degrilleur ");
        assert_eq!(l, vec!["Dégrilleur"]);
        assert_eq!(ajouter(&evs, "A", &l, "DÉGRILLEUR"), l, "pas de doublon");
        assert_eq!(
            ajouter(&evs, "A", &l, "Pompe,  P3"),
            vec!["Dégrilleur", "Pompe P3"]
        );
        let plein: Vec<String> = (0..10).map(|i| format!("E{i}")).collect();
        assert_eq!(ajouter(&evs, "A", &plein, "E99").len(), 10);
    }

    #[test]
    fn validation() {
        assert!(valider(&json!(["A", "B"])).is_ok());
        assert!(valider(&json!([])).is_err());
        assert!(valider(&json!(["A", "a"])).is_err());
        assert!(valider(&json!([" "])).is_err());
        assert!(valider(&json!(["x".repeat(81)])).is_err());
        assert!(valider(&json!("A")).is_err());
        let onze: Vec<String> = (0..11).map(|i| format!("E{i}")).collect();
        assert!(valider(&json!(onze)).is_err());
    }
}
