//! Anti-rejeu des en-têtes d'authentification (x-pointage-auth).
//!
//! Un en-tête signé reste valable 10 min (décalage d'horloge toléré). Sans
//! mémoire, quiconque l'intercepte pourrait le rejouer pendant ce temps : le
//! nœud retient donc chaque signature acceptée jusqu'à son expiration et
//! refuse de la revoir. Le téléphone signe chaque requête avec un horodatage
//! strictement croissant, donc deux requêtes légitimes ne se ressemblent jamais.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// Durée de validité d'un en-tête, de part et d'autre de l'heure du nœud.
const VALIDITE_MS: i64 = 10 * 60_000;

#[derive(Default)]
pub struct Vus {
    signatures: HashMap<String, i64>,
}

impl Vus {
    /// Vrai la première fois qu'une signature est présentée pendant sa validité.
    pub fn premiere_fois(&mut self, signature: &str, horodatage: i64, maintenant: i64) -> bool {
        self.signatures
            .retain(|_, ts| (maintenant - *ts).abs() <= VALIDITE_MS);
        self.signatures
            .insert(signature.to_string(), horodatage)
            .is_none()
    }
}

static VUS: LazyLock<Mutex<Vus>> = LazyLock::new(Mutex::default);

/// À appeler après une authentification réussie : refuse un en-tête déjà servi.
pub fn controler(entete: &str) -> Result<(), String> {
    let mut p = entete.rsplitn(2, '.');
    let sig = p.next().unwrap_or("");
    let ts = p
        .next()
        .and_then(|r| r.rsplit('.').next())
        .and_then(|t| t.parse::<i64>().ok())
        .unwrap_or(0);
    let neuf = VUS.lock().unwrap_or_else(|e| e.into_inner()).premiere_fois(
        sig,
        ts,
        pointage_core::journal::now_ms(),
    );
    if neuf {
        Ok(())
    } else {
        Err("requête déjà reçue".into())
    }
}

/// Authentification du cœur, suivie de l'anti-rejeu.
pub trait AuthentifierUneFois {
    fn authentifier_une_fois(&self, entete: &str, quoi: &str) -> Result<String, String>;
}

impl AuthentifierUneFois for pointage_core::journal::Journal {
    fn authentifier_une_fois(&self, entete: &str, quoi: &str) -> Result<String, String> {
        let cle = self.authentifier(entete, quoi)?;
        controler(entete)?;
        Ok(cle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_signature_ne_sert_qu_une_fois_puis_s_oublie() {
        let mut v = Vus::default();
        assert!(v.premiere_fois("s1", 1_000, 1_000));
        assert!(!v.premiere_fois("s1", 1_000, 2_000), "rejeu refusé");
        assert!(v.premiere_fois("s2", 1_500, 2_000));
        // Après expiration, l'en-tête serait de toute façon refusé comme trop ancien.
        v.premiere_fois(
            "s3",
            1_000 + VALIDITE_MS + 5_000,
            1_000 + VALIDITE_MS + 5_000,
        );
        assert!(
            !v.signatures.contains_key("s1"),
            "les signatures expirées sont purgées"
        );
    }
}
