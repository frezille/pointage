//! Règles de la boîte qui ne dépendent pas de Cloudflare : testées sur la machine,
//! sans Worker. Mêmes constantes et mêmes refus que la boîte Docker (node/src/boite.rs).

use sha2::{Digest, Sha256};

pub const VERSION_ENVELOPPE: u8 = 1;
/// Taille maximale d'une enveloppe d'événement, en octets.
pub const ENVELOPPE_MAX: usize = 6 * 1024 * 1024;
/// Taille maximale d'un fichier chiffré : photo maximale (5 Mo) plus la marge d'enveloppe.
pub const FICHIER_MAX: usize = 5 * 1024 * 1024 + 1024;
/// version(1) + époque(4) + nonce(24).
pub const ENTETE: usize = 1 + 4 + 24;
/// Enveloppes rendues par lecture, et poids maximal d'une réponse.
pub const LECTURE_MAX: usize = 500;
pub const LECTURE_OCTETS_MAX: usize = 8 * 1024 * 1024;
/// Rythme normal de synchro d'un téléphone au premier plan, en secondes.
pub const DELAI_NORMAL: u32 = 30;
const MS_PAR_JOUR: u64 = 86_400_000;

/// Vrai pour 64 caractères hexadécimaux minuscules (identifiant, jeton, nom de fichier).
pub fn id_valide(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// Une enveloppe a au moins son en-tête, une charge, et la bonne version.
pub fn enveloppe_valide(octets: &[u8], max: usize) -> bool {
    octets.len() > ENTETE && octets.len() <= max && octets[0] == VERSION_ENVELOPPE
}

/// SHA-256 du jeton en hexadécimal : la boîte ne garde que cela.
pub fn hash_jeton(jeton: &str) -> String {
    hex::encode(Sha256::digest(jeton.as_bytes()))
}

/// Comparaison en temps constant de deux chaînes de même longueur.
pub fn egaux(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Numéro du jour UTC : les compteurs de requêtes repartent à zéro à minuit UTC,
/// comme les quotas de Cloudflare.
pub fn jour(ms: u64) -> u64 {
    ms / MS_PAR_JOUR
}

/// Délai de synchro conseillé aux téléphones, selon la part du budget de requêtes
/// du jour déjà consommée par cette boîte : le serveur ralentit l'appli avant le quota.
pub fn delai_conseille(requetes: u32, budget: u32) -> u32 {
    let budget = budget.max(1) as u64;
    match requetes as u64 * 100 / budget {
        0..=49 => DELAI_NORMAL,
        50..=79 => 60,
        80..=99 => 180,
        _ => 900,
    }
}

/// Au-delà de 100 % du budget, les lectures sont refusées (429) ; les dépôts passent
/// toujours : un pointage ne se perd pas parce que le fil est ralenti.
pub fn lecture_refusee(requetes: u32, budget: u32) -> bool {
    requetes > budget
}

/// Parmi des enveloppes (rang, taille), garde le préfixe qui tient dans la réponse :
/// au plus 500, environ 8 Mo, et au moins une.
pub fn tenir_dans_reponse(tailles: &[(i64, usize)]) -> usize {
    let mut total = 0;
    for (i, (_, t)) in tailles.iter().enumerate() {
        total += t;
        if i >= LECTURE_MAX || (i > 0 && total > LECTURE_OCTETS_MAX) {
            return i;
        }
    }
    tailles.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiants() {
        assert!(id_valide(&"a".repeat(64)));
        assert!(!id_valide(&"A".repeat(64)));
        assert!(!id_valide(&"a".repeat(63)));
        assert!(!id_valide("vapid"));
    }

    #[test]
    fn enveloppes() {
        let mut e = vec![1u8; ENTETE + 1];
        assert!(enveloppe_valide(&e, ENVELOPPE_MAX));
        e.truncate(ENTETE);
        assert!(!enveloppe_valide(&e, ENVELOPPE_MAX));
        let mut e = vec![2u8; ENTETE + 1];
        assert!(!enveloppe_valide(&e, ENVELOPPE_MAX));
        e[0] = 1;
        assert!(!enveloppe_valide(&e, ENTETE));
    }

    #[test]
    fn jetons() {
        let h = hash_jeton(&"b".repeat(64));
        assert!(id_valide(&h));
        assert!(egaux(&h, &hash_jeton(&"b".repeat(64))));
        assert!(!egaux(&h, &hash_jeton(&"c".repeat(64))));
        assert!(!egaux("ab", "abc"));
    }

    #[test]
    fn le_delai_monte_avec_la_consommation() {
        assert_eq!(delai_conseille(0, 5000), 30);
        assert_eq!(delai_conseille(2499, 5000), 30);
        assert_eq!(delai_conseille(2500, 5000), 60);
        assert_eq!(delai_conseille(4000, 5000), 180);
        assert_eq!(delai_conseille(5000, 5000), 900);
        assert!(!lecture_refusee(5000, 5000));
        assert!(lecture_refusee(5001, 5000));
        // Budget nul : pas de division par zéro.
        assert_eq!(delai_conseille(1, 0), 900);
    }

    #[test]
    fn le_jour_change_a_minuit_utc() {
        assert_eq!(jour(0), 0);
        assert_eq!(jour(86_399_999), 0);
        assert_eq!(jour(86_400_000), 1);
    }

    #[test]
    fn reponse_de_lecture_bornee() {
        let petites: Vec<(i64, usize)> = (1..=600).map(|r| (r, 100)).collect();
        assert_eq!(tenir_dans_reponse(&petites), LECTURE_MAX);
        let grosses = vec![(1, 5_000_000), (2, 5_000_000), (3, 5_000_000)];
        assert_eq!(tenir_dans_reponse(&grosses), 1);
        // Une seule enveloppe plus grosse que le plafond est quand même rendue.
        assert_eq!(tenir_dans_reponse(&[(1, 9_000_000)]), 1);
        assert_eq!(tenir_dans_reponse(&[]), 0);
    }
}
