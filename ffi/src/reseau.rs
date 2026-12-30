//! Synchro et échanges réseau, exposés aux applis (ADR 0017). Toute la logique est
//! dans `pointage_core::synchro` ; ici, seulement les types vus par Kotlin et Swift,
//! et le transport HTTP que chaque système implémente.

use crate::{Appareil, ErreurPointage, R};
use pointage_core::journal::ListePhotos;
use pointage_core::{liens, synchro};
use std::collections::HashMap;

/// Requête construite par le cœur. Le système l'envoie telle quelle, sans suivre
/// de redirection, avec ses propres certificats, proxy et VPN.
#[derive(uniffi::Record)]
pub struct Requete {
    pub methode: String,
    pub url: String,
    pub entetes: HashMap<String, String>,
    pub corps: Option<Vec<u8>>,
    /// Délai de lecture de la réponse.
    pub delai_ms: u32,
}

#[derive(uniffi::Record)]
pub struct Reponse {
    pub code: u16,
    pub corps: Vec<u8>,
    /// En-têtes de la réponse, tels que le système les rend (la casse des noms est sans effet).
    pub entetes: HashMap<String, String>,
}

/// Implémenté par chaque système (HttpURLConnection, URLSession). Une erreur, c'est
/// seulement « pas de réponse » ; un code HTTP d'erreur se rend dans `Reponse`.
#[uniffi::export(with_foreign)]
pub trait Transport: Send + Sync {
    fn envoyer(&self, requete: Requete) -> Result<Reponse, ErreurPointage>;
}

/// Pont entre le transport du système et celui qu'attend le cœur.
struct Pont<'a>(&'a dyn Transport);

impl synchro::Transport for Pont<'_> {
    fn envoyer(&self, r: synchro::Requete) -> Result<synchro::Reponse, String> {
        let rep = self
            .0
            .envoyer(Requete {
                methode: r.methode,
                url: r.url,
                entetes: r.entetes.into_iter().collect(),
                corps: r.corps,
                delai_ms: r.delai_ms,
            })
            .map_err(|e| e.to_string())?;
        Ok(synchro::Reponse {
            code: rep.code,
            corps: rep.corps,
            entetes: rep
                .entetes
                .into_iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v))
                .collect(),
        })
    }
}

#[derive(uniffi::Enum)]
pub enum Voie {
    Noeud,
    Boite,
}

impl From<synchro::Voie> for Voie {
    fn from(v: synchro::Voie) -> Self {
        match v {
            synchro::Voie::Noeud => Voie::Noeud,
            synchro::Voie::Boite => Voie::Boite,
        }
    }
}

/// Lien d'invitation lu (ADR 0001, 0006, 0014).
#[derive(uniffi::Record)]
pub struct Invitation {
    pub noeud: Option<String>,
    pub code: String,
    pub entreprise: Option<String>,
    pub boite: bool,
}

#[derive(uniffi::Record)]
pub struct DefiConsole {
    pub debut_cle: String,
    pub defi: String,
}

#[derive(uniffi::Record)]
pub struct Rattachement {
    pub code: String,
    pub origine: String,
}

#[derive(uniffi::Record)]
pub struct Provenance {
    pub appareil: String,
    pub ip: Option<String>,
    pub age_ms: i64,
}

/// Réglages tenus par une version précédente de l'appli, à reprendre une fois.
#[derive(uniffi::Record)]
pub struct AnciensReglages {
    pub noeud: Option<String>,
    pub boite: Option<String>,
    pub rang: i64,
    pub rang_boite: i64,
    pub derniere_synchro: i64,
    pub entreprise_attendue: Option<String>,
    pub photos_boite: Vec<String>,
    pub photos_expirees_boite: Vec<String>,
}

/// Lit un lien d'invitation, ou un code seul tapé à la main.
#[uniffi::export]
pub fn lire_invitation(texte: String) -> Invitation {
    let i = liens::lire_invitation(&texte);
    Invitation {
        noeud: i.noeud,
        code: i.code,
        entreprise: i.entreprise,
        boite: i.boite,
    }
}

/// QR de la console du nœud (ADR 0009) ; `None` si le texte n'en est pas un.
#[uniffi::export]
pub fn lire_defi_console(texte: String) -> Option<DefiConsole> {
    liens::lire_defi_console(&texte).map(|d| DefiConsole {
        debut_cle: d.debut_cle,
        defi: d.defi,
    })
}

/// QR d'un nœud vierge (ADR 0010) ; `None` si le texte n'en est pas un.
#[uniffi::export]
pub fn lire_rattachement(texte: String) -> Option<Rattachement> {
    liens::lire_rattachement(&texte).map(|r| Rattachement {
        code: r.code,
        origine: r.origine,
    })
}

const REPRIS: &str = "reglages_repris";

impl Appareil {
    fn reseau<T>(&self, f: impl FnOnce(&synchro::Synchro) -> Result<T, String>) -> R<T> {
        let pont = Pont(self.transport.as_ref());
        Ok(f(&synchro::Synchro::new(&self.j, &pont))?)
    }

    fn adresse(&self, cle: &str) -> R<Option<String>> {
        Ok(self.j().reglage(cle)?)
    }

    fn regler_adresse(&self, cle: &str, adresse: String) -> R<Option<String>> {
        Ok(synchro::regler_adresse(&self.j(), cle, &adresse)?)
    }
}

#[uniffi::export]
impl Appareil {
    /// Synchronise avec le nœud et la boîte réglés. `discrete` : si une synchro tourne
    /// déjà, rend `false` sans attendre ; sinon on l'attend.
    pub fn synchroniser(
        &self,
        canal_affiche: Option<String>,
        reseau_libre: bool,
        discrete: bool,
    ) -> R<bool> {
        let _verrou = match self.synchro.try_lock() {
            Ok(v) => v,
            Err(_) if discrete => return Ok(false),
            Err(_) => self.synchro.lock().unwrap_or_else(|e| e.into_inner()),
        };
        let o = synchro::Options {
            canal_affiche,
            reseau_libre,
        };
        self.reseau(|s| s.lancer(&o))?;
        Ok(true)
    }

    /// Rejoint une entreprise par son lien d'invitation ; `adresse` remplace l'hôte du lien.
    pub fn rejoindre(&self, lien: String, adresse: String, prenom: String) -> R<Voie> {
        let _verrou = self.synchro.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self
            .reseau(|s| s.rejoindre(&lien, &adresse, &prenom))?
            .into())
    }

    pub fn noeud(&self) -> R<Option<String>> {
        self.adresse(synchro::reglage::NOEUD)
    }

    pub fn boite(&self) -> R<Option<String>> {
        self.adresse(synchro::reglage::BOITE)
    }

    /// Adresse du nœud saisie (vide : l'efface) ; rend l'adresse retenue.
    pub fn regler_noeud(&self, adresse: String) -> R<Option<String>> {
        self.regler_adresse(synchro::reglage::NOEUD, adresse)
    }

    pub fn regler_boite(&self, adresse: String) -> R<Option<String>> {
        self.regler_adresse(synchro::reglage::BOITE, adresse)
    }

    /// Heure de la dernière synchro réussie (ms), 0 si jamais.
    pub fn derniere_synchro(&self) -> R<i64> {
        Ok(self
            .j()
            .reglage_nombre(synchro::reglage::DERNIERE_SYNCHRO)?)
    }

    /// Délai (s) que la boîte demande avant la prochaine synchro (ADR 0023), `None` pour une
    /// boîte qui garde l'attente longue : le téléphone n'a alors rien à espacer.
    pub fn delai_boite(&self) -> R<Option<u32>> {
        self.reseau(|s| s.delai_boite())
    }

    /// Attente longue sur la boîte (jusqu'à 50 s) : vrai s'il y a du nouveau. Sur une boîte
    /// à délai, la réponse est immédiate : l'appelant attend `delai_boite` avant de revenir.
    pub fn attendre_boite(&self) -> R<bool> {
        self.reseau(|s| s.attendre_boite())
    }

    pub fn cle_vapid(&self) -> R<String> {
        self.reseau(|s| s.cle_vapid())
    }

    /// Abonne ce téléphone aux réveils de la boîte.
    pub fn abonner_reveils(&self, endpoint: String, p256dh: String, auth: String) -> R<()> {
        self.reseau(|s| s.abonner(&endpoint, &p256dh, &auth))
    }

    pub fn provenance_console(&self, defi: DefiConsole) -> R<Provenance> {
        let d = liens::DefiConsole {
            debut_cle: defi.debut_cle,
            defi: defi.defi,
        };
        let p = self.reseau(|s| s.provenance(&d))?;
        Ok(Provenance {
            appareil: p.appareil,
            ip: p.ip,
            age_ms: p.age_ms,
        })
    }

    pub fn accepter_console(&self, defi: DefiConsole) -> R<()> {
        let d = liens::DefiConsole {
            debut_cle: defi.debut_cle,
            defi: defi.defi,
        };
        self.reseau(|s| s.accepter_defi(&d))
    }

    /// Rattache un nœud vierge par son QR (ADR 0010), puis règle son adresse.
    pub fn rattacher_noeud(&self, r: Rattachement) -> R<()> {
        let r = liens::Rattachement {
            code: r.code,
            origine: r.origine,
        };
        self.reseau(|s| s.rattacher(&r))
    }

    /// Paramètres de clé du lien d'invitation (`&k=…`, et après une rotation `&n=…&k0=…`).
    pub fn parametres_cle_invitation(&self) -> R<String> {
        let j = self.j();
        let courante = j.cle_entreprise()?;
        let adresse = j.cle_adresse()?;
        Ok(liens::parametres_cle(
            courante.as_deref(),
            j.epoque_courante()?,
            adresse.as_deref(),
        ))
    }

    /// Reprend une seule fois les réglages d'une version précédente de l'appli (gardés
    /// alors par le système). Ensuite sans effet : le cœur fait foi.
    pub fn reprendre_reglages(&self, anciens: AnciensReglages) -> R<()> {
        use synchro::reglage::*;
        let mut j = self.j();
        if j.reglage(REPRIS)?.is_some() {
            return Ok(());
        }
        let nombre = |n: i64| (n > 0).then(|| n.to_string());
        let valeurs = [
            (NOEUD, anciens.noeud),
            (BOITE, anciens.boite),
            (RANG, nombre(anciens.rang)),
            (RANG_BOITE, nombre(anciens.rang_boite)),
            (DERNIERE_SYNCHRO, nombre(anciens.derniere_synchro)),
            (ENTREPRISE_ATTENDUE, anciens.entreprise_attendue.clone()),
        ];
        for (cle, v) in valeurs {
            if let Some(v) = v.filter(|v| !v.trim().is_empty()) {
                j.regler(cle, Some(&v))?;
            }
        }
        for h in &anciens.photos_boite {
            j.lister_photo(ListePhotos::DeposeesBoite, h)?;
        }
        for h in &anciens.photos_expirees_boite {
            j.lister_photo(ListePhotos::ExpireesBoite, h)?;
        }
        if let Some(id) = anciens.entreprise_attendue {
            j.attendre_entreprise(&id)?;
        }
        j.regler(REPRIS, Some("1"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct SansReseau;

    impl Transport for SansReseau {
        fn envoyer(&self, _: Requete) -> Result<Reponse, ErreurPointage> {
            Err(ErreurPointage::Refus {
                detail: "Pas de réseau".into(),
            })
        }
    }

    fn appareil() -> Arc<Appareil> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!(
            "pointage-ffi-{}-{}-{n}",
            std::process::id(),
            pointage_core::journal::now_ms()
        ));
        std::fs::create_dir_all(&d).unwrap();
        Appareil::ouvrir(d.to_string_lossy().into(), Arc::new(SansReseau)).unwrap()
    }

    fn anciens(noeud: &str) -> AnciensReglages {
        AnciensReglages {
            noeud: Some(noeud.into()),
            boite: None,
            rang: 12,
            rang_boite: 0,
            derniere_synchro: 1_797_000_000_000,
            entreprise_attendue: None,
            photos_boite: vec!["a".repeat(64)],
            photos_expirees_boite: vec![],
        }
    }

    #[test]
    fn reglages_repris_une_seule_fois() {
        let a = appareil();
        a.reprendre_reglages(anciens("https://exemple.fr")).unwrap();
        a.reprendre_reglages(anciens("https://autre.exemple.fr"))
            .unwrap();
        assert_eq!(a.noeud().unwrap().as_deref(), Some("https://exemple.fr"));
        assert_eq!(a.boite().unwrap(), None);
        assert_eq!(a.derniere_synchro().unwrap(), 1_797_000_000_000);
        assert_eq!(a.j().reglage_nombre(synchro::reglage::RANG).unwrap(), 12);
        assert!(
            a.j()
                .photo_listee(ListePhotos::DeposeesBoite, &"a".repeat(64))
                .unwrap()
        );
    }

    #[test]
    fn erreur_du_transport_remonte_telle_quelle() {
        let a = appareil();
        assert_eq!(
            a.regler_noeud(" https://exemple.fr/ ".into())
                .unwrap()
                .as_deref(),
            Some("https://exemple.fr")
        );
        let e = a.synchroniser(None, false, false).unwrap_err();
        assert_eq!(e.to_string(), "Pas de réseau");
        assert_eq!(a.regler_noeud("".into()).unwrap(), None);
        assert!(a.synchroniser(None, false, false).unwrap());
    }
}
