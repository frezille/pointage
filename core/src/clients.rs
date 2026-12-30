//! Vue clients, machines et historique (ADR 0022, lot A).
//!
//! Rien n'est stocké : tout se déduit des chantiers (fiche corrigée, ADR 0020,
//! et équipements en étiquettes, ADR 0019). Une machine est une étiquette
//! d'équipement chez un client, comparée au sens de `equipements::cle`. Un
//! chantier sans client est regroupé sous un client au nom vide, que l'appli
//! présente à part pour qu'on le corrige.

use crate::chantiers;
use crate::equipements::cle;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Un client et ce qu'on sait de lui.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientVue {
    pub nom: String,
    pub machines: u32,
    pub chantiers: u32,
    /// Heure (ms) du dernier chantier créé.
    pub derniere_ts: i64,
}

/// Une machine d'un client.
#[derive(Debug, Clone, PartialEq)]
pub struct MachineVue {
    pub nom: String,
    pub interventions: u32,
    pub derniere_ts: i64,
}

/// Un chantier vu comme une intervention.
#[derive(Debug, Clone, PartialEq)]
pub struct Intervention {
    pub canal: String,
    pub client: String,
    pub motif: String,
    pub auteur: String,
    pub ts: i64,
    pub cloture: bool,
}

struct Chantier {
    canal: String,
    fiche: chantiers::Fiche,
    auteur: String,
    ts: i64,
}

fn chantiers_du_journal(evs: &[Value]) -> Vec<Chantier> {
    let mut fiches = chantiers::fiches(evs);
    evs.iter()
        .filter(|e| e["type"] == "canal.creation")
        .filter_map(|e| {
            let canal = e["hash"].as_str()?.to_string();
            Some(Chantier {
                fiche: fiches.remove(&canal)?,
                canal,
                auteur: e["auteur"].as_str().unwrap_or("").to_string(),
                ts: e["ts"].as_i64().unwrap_or(0),
            })
        })
        .collect()
}

/// Chantiers clôturés : la dernière clôture ou réouverture du journal l'emporte.
fn clotures(evs: &[Value]) -> HashSet<String> {
    let mut s = HashSet::new();
    for e in evs {
        let canal = e["corps"]["canal"].as_str().unwrap_or("").to_string();
        match e["type"].as_str() {
            Some("canal.cloture") => {
                s.insert(canal);
            }
            Some("canal.reouverture") => {
                s.remove(&canal);
            }
            _ => {}
        }
    }
    s
}

/// Tous les clients, le plus récent d'abord. L'orthographe gardée est la plus récente.
pub fn clients(evs: &[Value]) -> Vec<ClientVue> {
    // clé → (client, clés des machines, chantiers)
    let mut m: HashMap<String, (ClientVue, HashSet<String>)> = HashMap::new();
    for c in chantiers_du_journal(evs) {
        let x = m.entry(cle(&c.fiche.client)).or_insert_with(|| {
            (
                ClientVue {
                    nom: String::new(),
                    machines: 0,
                    chantiers: 0,
                    derniere_ts: 0,
                },
                HashSet::new(),
            )
        });
        if c.ts >= x.0.derniere_ts {
            x.0.nom = c.fiche.client.clone();
            x.0.derniere_ts = c.ts;
        }
        x.0.chantiers += 1;
        x.1.extend(c.fiche.equipements.iter().map(|n| cle(n)));
    }
    let mut l: Vec<ClientVue> = m
        .into_values()
        .map(|(mut v, machines)| {
            v.machines = machines.len() as u32;
            v
        })
        .collect();
    l.sort_by(|a, b| b.derniere_ts.cmp(&a.derniere_ts).then(a.nom.cmp(&b.nom)));
    l
}

/// Machines d'un client, la plus récemment visitée d'abord.
pub fn machines_du_client(evs: &[Value], client: &str) -> Vec<MachineVue> {
    let k = cle(client);
    let mut m: HashMap<String, MachineVue> = HashMap::new();
    for c in chantiers_du_journal(evs) {
        if cle(&c.fiche.client) != k {
            continue;
        }
        for n in &c.fiche.equipements {
            let x = m.entry(cle(n)).or_insert_with(|| MachineVue {
                nom: n.clone(),
                interventions: 0,
                derniere_ts: 0,
            });
            x.interventions += 1;
            if c.ts >= x.derniere_ts {
                x.nom = n.clone();
                x.derniere_ts = c.ts;
            }
        }
    }
    let mut l: Vec<MachineVue> = m.into_values().collect();
    l.sort_by(|a, b| b.derniere_ts.cmp(&a.derniere_ts).then(a.nom.cmp(&b.nom)));
    l
}

/// Interventions d'un client : toutes, ou celles d'une machine. Les plus récentes d'abord.
pub fn interventions(evs: &[Value], client: &str, machine: Option<&str>) -> Vec<Intervention> {
    let k = cle(client);
    let km = machine.map(cle);
    let clo = clotures(evs);
    let mut l: Vec<Intervention> = chantiers_du_journal(evs)
        .into_iter()
        .filter(|c| cle(&c.fiche.client) == k)
        .filter(|c| {
            km.as_ref()
                .is_none_or(|m| c.fiche.equipements.iter().any(|n| &cle(n) == m))
        })
        .map(|c| Intervention {
            cloture: clo.contains(&c.canal),
            canal: c.canal,
            client: c.fiche.client,
            motif: c.fiche.motif,
            auteur: c.auteur,
            ts: c.ts,
        })
        .collect();
    l.sort_by_key(|i| std::cmp::Reverse(i.ts));
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn creation(h: &str, ts: i64, corps: Value) -> Value {
        json!({"type":"canal.creation","hash":h,"ts":ts,"auteur":"a","corps":corps})
    }

    fn journal() -> Vec<Value> {
        vec![
            creation(
                "c1",
                100,
                json!({"client":"Brasserie du Port","motif":"Fuite","equipements":["Presse P3","Compresseur C1"]}),
            ),
            creation(
                "c2",
                200,
                json!({"client":"brasserie du port","motif":"Graissage","equipements":["presse  p3"]}),
            ),
            creation(
                "c3",
                300,
                json!({"client":"Laiterie","equipement":"Pompe 2"}),
            ),
            creation(
                "c4",
                50,
                json!({"client":"","motif":"?","equipements":["Presse P3"]}),
            ),
            json!({"type":"canal.cloture","hash":"x","corps":{"canal":"c1"}}),
        ]
    }

    #[test]
    fn clients_regroupes_sans_casse_ni_espaces() {
        let l = clients(&journal());
        let noms: Vec<_> = l
            .iter()
            .map(|c| (c.nom.as_str(), c.machines, c.chantiers))
            .collect();
        assert_eq!(
            noms,
            vec![("Laiterie", 1, 1), ("brasserie du port", 2, 2), ("", 1, 1)]
        );
    }

    #[test]
    fn machines_comptees_par_etiquette() {
        let l = machines_du_client(&journal(), "Brasserie du Port");
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].nom.as_str(), l[0].interventions), ("presse p3", 2));
        assert_eq!(l[0].derniere_ts, 200);
        assert_eq!(l[1].nom, "Compresseur C1");
    }

    #[test]
    fn historique_d_une_machine_recent_d_abord_avec_cloture() {
        let l = interventions(&journal(), "Brasserie du Port", Some("Presse P3"));
        let v: Vec<_> = l.iter().map(|i| (i.canal.as_str(), i.cloture)).collect();
        assert_eq!(v, vec![("c2", false), ("c1", true)]);
        assert_eq!(
            interventions(&journal(), "Brasserie du Port", None).len(),
            2
        );
    }

    #[test]
    fn la_machine_d_un_autre_client_n_est_pas_melangee() {
        assert!(interventions(&journal(), "Laiterie", Some("Presse P3")).is_empty());
    }

    #[test]
    fn client_corrige_rejoint_le_bon_client() {
        let mut j = journal();
        j.push(json!({"type":"canal.modification","hash":"m","ts":400,"corps":{"canal":"c4","client":"Brasserie du Port"}}));
        assert_eq!(
            interventions(&j, "Brasserie du Port", Some("Presse P3")).len(),
            3
        );
    }

    #[test]
    fn reouverture_annule_la_cloture() {
        let mut j = journal();
        j.push(json!({"type":"canal.reouverture","hash":"r","corps":{"canal":"c1"}}));
        assert!(
            !interventions(&j, "Brasserie du Port", None)
                .iter()
                .any(|i| i.cloture)
        );
    }
}
