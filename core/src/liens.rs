//! Lecture des liens et des QR que l'appli reçoit (ADR 0017) : lien d'invitation
//! (ADR 0001, 0006, 0014), défi de la console (ADR 0009), rattachement d'un nœud
//! vierge (ADR 0010). Ces fonctions ne font aucun appel réseau.

use std::collections::HashMap;

/// Lien d'invitation : `https://hôte#rejoindre=CODE&e=ID&k=CLÉ&b=1&v=2`, et après une
/// rotation de clé (ADR 0014) `&k=CLÉ COURANTE&n=ÉPOQUE&k0=CLÉ D'ADRESSE`. Tout est
/// dans le fragment (#), que le client HTTP ne transmet jamais au serveur : la clé de
/// l'entreprise ne quitte pas les téléphones. `b=1` : l'hôte est une boîte, pas un nœud.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Invitation {
    /// Origine du lien (`schéma://hôte[:port]`), si le texte en a une.
    pub noeud: Option<String>,
    pub code: String,
    pub entreprise: Option<String>,
    pub cle: Option<Vec<u8>>,
    pub boite: bool,
    /// Époque de `cle` (0 sans rotation) et clé d'époque 0, qui donne l'adresse de la boîte.
    pub epoque: u32,
    pub cle_adresse: Option<Vec<u8>>,
}

/// Lit un lien d'invitation, ou un code seul tapé à la main.
pub fn lire_invitation(texte: &str) -> Invitation {
    let t = texte.trim();
    let Some((avant, fragment)) = t.split_once('#') else {
        return Invitation {
            code: t.to_string(),
            ..Default::default()
        };
    };
    let params: HashMap<&str, String> = fragment
        .split('&')
        .filter_map(|p| p.split_once('='))
        .filter(|(k, _)| !k.is_empty())
        .map(|(k, v)| (k, decoder_pourcent(v)))
        .collect();
    let cle = |nom: &str| {
        params
            .get(nom)
            .and_then(|v| de_base64url(v))
            .filter(|c| c.len() == 32)
    };
    Invitation {
        noeud: origine(avant),
        code: params.get("rejoindre").cloned().unwrap_or_default(),
        entreprise: params.get("e").cloned(),
        cle: cle("k"),
        boite: params.get("b").is_some_and(|b| b == "1"),
        epoque: params.get("n").and_then(|n| n.parse().ok()).unwrap_or(0),
        cle_adresse: cle("k0"),
    }
}

/// `schéma://hôte[:port]` d'une URL, sans chemin ni identifiants ; `None` sans schéma ou sans hôte.
pub fn origine(url: &str) -> Option<String> {
    let (schema, reste) = url.split_once("://")?;
    let schema_valide = schema.starts_with(|c: char| c.is_ascii_alphabetic())
        && schema
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let autorite = reste.split(['/', '?']).next().unwrap_or("");
    let autorite = autorite.rsplit_once('@').map_or(autorite, |(_, h)| h);
    let hote = autorite.trim_end_matches(':');
    (schema_valide && !hote.is_empty()).then(|| format!("{schema}://{hote}"))
}

/// QR affiché par la console du nœud : `pointage-console:1:<début de la clé du nœud>:<défi>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefiConsole {
    pub debut_cle: String,
    pub defi: String,
}

pub fn lire_defi_console(texte: &str) -> Option<DefiConsole> {
    let p: Vec<&str> = texte.trim().split(':').collect();
    let hex_valide = |s: &str| {
        (16..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if p.len() != 4
        || p[0] != "pointage-console"
        || p[1] != "1"
        || !hex_valide(p[2])
        || !hex_valide(p[3])
    {
        return None;
    }
    Some(DefiConsole {
        debut_cle: p[2].to_string(),
        defi: p[3].to_string(),
    })
}

/// QR d'un nœud vierge (ADR 0010) : `pointage-noeud:2:<code des logs>:<adresse du nœud>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rattachement {
    pub code: String,
    pub origine: String,
}

/// Le code lu dans les logs voyage dans le QR et revient au nœud avec le journal.
/// L'adresse doit être en HTTPS, sauf le nœud local pendant un essai.
pub fn lire_rattachement(texte: &str) -> Option<Rattachement> {
    let reste = texte.trim().strip_prefix("pointage-noeud:2:")?;
    let (code, adresse) = reste.split_once(':')?;
    let code_valide = code.len() == 6
        && code
            .bytes()
            .all(|b| matches!(b, b'2'..=b'9' | b'A'..=b'H' | b'J'..=b'N' | b'P'..=b'Z'));
    let https = adresse.strip_prefix("https://").is_some_and(|h| {
        !h.is_empty()
            && h.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
    });
    let local = ["http://localhost", "http://127.0.0.1"].iter().any(|d| {
        adresse.strip_prefix(d).is_some_and(|port| {
            port.is_empty()
                || port
                    .strip_prefix(':')
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
    });
    (code_valide && (https || local)).then(|| Rattachement {
        code: code.to_string(),
        origine: adresse.to_string(),
    })
}

/// Paramètres de clé d'un lien d'invitation : `&k=CLÉ`, et après une rotation (ADR 0014)
/// `&k=CLÉ COURANTE&n=ÉPOQUE&k0=CLÉ D'ADRESSE`. Vide sans clé d'entreprise.
pub fn parametres_cle(courante: Option<&[u8]>, epoque: u32, adresse: Option<&[u8]>) -> String {
    let Some(courante) = courante else {
        return String::new();
    };
    let k = en_base64url(courante);
    match adresse {
        Some(a) if epoque > 0 => format!("&k={k}&n={epoque}&k0={}", en_base64url(a)),
        _ => format!("&k={k}"),
    }
}

/// Décodage des paramètres d'URL : `+` vaut une espace, `%XX` un octet.
fn decoder_pourcent(v: &str) -> String {
    let b = v.as_bytes();
    let mut sortie = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let octet = match b[i] {
            b'+' => b' ',
            b'%' => match v
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                Some(o) => {
                    i += 2;
                    o
                }
                None => b'%',
            },
            o => o,
        };
        sortie.push(octet);
        i += 1;
    }
    String::from_utf8_lossy(&sortie).into_owned()
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64url sans `=` final (forme des clés dans les liens d'invitation).
pub fn en_base64url(octets: &[u8]) -> String {
    let mut s = String::with_capacity(octets.len().div_ceil(3) * 4);
    for bloc in octets.chunks(3) {
        let n = bloc
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &o)| n | (o as u32) << (16 - 8 * i));
        for i in 0..=bloc.len() {
            s.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

/// Base64url, avec ou sans `=` final ; `None` si un caractère n'en est pas.
pub fn de_base64url(texte: &str) -> Option<Vec<u8>> {
    let t = texte.trim_end_matches('=').as_bytes();
    if t.len() % 4 == 1 {
        return None;
    }
    let mut sortie = Vec::with_capacity(t.len() * 3 / 4);
    for bloc in t.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in bloc.iter().enumerate() {
            let v = ALPHABET.iter().position(|&a| a == c)? as u32;
            n |= v << (18 - 6 * i);
        }
        for i in 0..bloc.len() - 1 {
            sortie.push((n >> (16 - 8 * i)) as u8);
        }
    }
    Some(sortie)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_aller_retour() {
        for n in 0..40 {
            let octets: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            let t = en_base64url(&octets);
            assert!(!t.contains('='));
            assert_eq!(de_base64url(&t).unwrap(), octets);
        }
        assert_eq!(en_base64url(b"\xfb\xff"), "-_8");
        assert_eq!(de_base64url("-_8=").unwrap(), b"\xfb\xff");
        assert_eq!(de_base64url("ab/c"), None);
        assert_eq!(de_base64url("abcde"), None);
    }

    #[test]
    fn invitation_vers_un_noeud() {
        let inv =
            lire_invitation(" https://exemple.fr:8443/#rejoindre=ABCD-EFGH-JKLM&e=abc123&v=2 ");
        assert_eq!(inv.noeud.as_deref(), Some("https://exemple.fr:8443"));
        assert_eq!(inv.code, "ABCD-EFGH-JKLM");
        assert_eq!(inv.entreprise.as_deref(), Some("abc123"));
        assert_eq!((inv.cle, inv.boite, inv.epoque), (None, false, 0));
    }

    #[test]
    fn invitation_vers_une_boite_apres_rotation() {
        let k = en_base64url(&[7u8; 32]);
        let k0 = en_base64url(&[9u8; 32]);
        let inv = lire_invitation(&format!(
            "https://boite.exemple.fr/#rejoindre=ABCD&e=id&k={k}&n=3&k0={k0}&b=1&v=2"
        ));
        assert_eq!(inv.noeud.as_deref(), Some("https://boite.exemple.fr"));
        assert!(inv.boite);
        assert_eq!(inv.cle, Some(vec![7u8; 32]));
        assert_eq!(inv.epoque, 3);
        assert_eq!(inv.cle_adresse, Some(vec![9u8; 32]));
    }

    #[test]
    fn parametres_de_cle_relus_par_lire_invitation() {
        assert_eq!(parametres_cle(None, 0, None), "");
        let p = parametres_cle(Some(&[7u8; 32]), 0, Some(&[9u8; 32]));
        assert_eq!(p, format!("&k={}", en_base64url(&[7u8; 32])));
        let p = parametres_cle(Some(&[7u8; 32]), 2, Some(&[9u8; 32]));
        let inv = lire_invitation(&format!("https://exemple.fr/#rejoindre=X{p}"));
        assert_eq!(
            (inv.cle, inv.epoque, inv.cle_adresse),
            (Some(vec![7u8; 32]), 2, Some(vec![9u8; 32]))
        );
    }

    #[test]
    fn invitation_code_seul_ou_cle_invalide() {
        let inv = lire_invitation("ABCD-EFGH");
        assert_eq!((inv.noeud, inv.code.as_str()), (None, "ABCD-EFGH"));
        // Clé trop courte, époque négative, préfixe sans schéma : ignorés.
        let inv = lire_invitation("exemple.fr#rejoindre=X%2BY+Z&k=AAAA&n=-1");
        assert_eq!(inv.noeud, None);
        assert_eq!(inv.code, "X+Y Z");
        assert_eq!((inv.cle, inv.epoque), (None, 0));
    }

    #[test]
    fn origine_sans_chemin_ni_identifiants() {
        assert_eq!(
            origine("http://127.0.0.1:8080/x?y").as_deref(),
            Some("http://127.0.0.1:8080")
        );
        assert_eq!(
            origine("https://u:p@exemple.fr/").as_deref(),
            Some("https://exemple.fr")
        );
        assert_eq!(origine("https:///chemin"), None);
        assert_eq!(origine("://exemple.fr"), None);
    }

    #[test]
    fn defi_console() {
        let d = lire_defi_console("pointage-console:1:0123456789abcdef:fedcba9876543210").unwrap();
        assert_eq!(
            (d.debut_cle.as_str(), d.defi.as_str()),
            ("0123456789abcdef", "fedcba9876543210")
        );
        assert_eq!(
            lire_defi_console("pointage-console:2:0123456789abcdef:fedcba9876543210"),
            None
        );
        assert_eq!(
            lire_defi_console("pointage-console:1:0123456789ABCDEF:fedcba9876543210"),
            None
        );
        assert_eq!(
            lire_defi_console("pointage-console:1:0123:fedcba9876543210"),
            None
        );
    }

    #[test]
    fn rattachement_https_ou_local() {
        let r = lire_rattachement("pointage-noeud:2:AB2C3D:https://exemple.fr").unwrap();
        assert_eq!(
            (r.code.as_str(), r.origine.as_str()),
            ("AB2C3D", "https://exemple.fr")
        );
        assert!(lire_rattachement("pointage-noeud:2:AB2C3D:http://127.0.0.1:8080").is_some());
        assert!(lire_rattachement("pointage-noeud:2:AB2C3D:http://localhost").is_some());
        // HTTP hors local, code ambigu (I, O, 1), chemin dans l'adresse, adresse absente.
        assert!(lire_rattachement("pointage-noeud:2:AB2C3D:http://exemple.fr").is_none());
        assert!(lire_rattachement("pointage-noeud:2:AB2C3I:https://exemple.fr").is_none());
        assert!(lire_rattachement("pointage-noeud:2:AB2C3D:https://exemple.fr/x").is_none());
        assert!(lire_rattachement("pointage-noeud:2:AB2C3D").is_none());
        assert!(lire_rattachement("pointage-noeud:2:AB2C3D:http://127.0.0.1:").is_none());
    }
}
