//! Interface du cœur pour l'appli Android (ADR 0004). Le HTTP reste côté
//! Kotlin ; ici : identité de l'appareil, journal local, signatures, calculs.
//! Les événements passent en JSON (org.json est fourni par Android).

use pointage_core::heures;
use pointage_core::journal::Journal;
use std::sync::{Arc, Mutex};

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
pub enum ErreurPointage {
    Refus { detail: String },
}

impl std::fmt::Display for ErreurPointage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ErreurPointage::Refus { detail } = self;
        f.write_str(detail)
    }
}

impl From<String> for ErreurPointage {
    fn from(detail: String) -> Self {
        ErreurPointage::Refus { detail }
    }
}

type R<T> = Result<T, ErreurPointage>;

/// Un événement tel qu'il circule : texte signé tel quel et sa signature.
#[derive(uniffi::Record)]
pub struct Envoi {
    pub charge: String,
    pub sig: String,
}

#[derive(uniffi::Record)]
pub struct Membre {
    pub cle: String,
    pub nom: String,
    pub role: String,
}

#[derive(uniffi::Record)]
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
    pub amplitude_min: i64,
    pub sur_site_min: i64,
    pub corrige: bool,
    pub motifs: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct Totaux {
    pub sur_site: i64,
    pub pause: i64,
    pub trajet_atelier: i64,
    pub trajet_domicile: i64,
    pub trajet_autre: i64,
}

impl From<heures::Journee> for Journee {
    fn from(j: heures::Journee) -> Self {
        Self {
            amplitude_min: j.amplitude_min(),
            sur_site_min: j.sur_site_min(),
            hash: j.hash,
            auteur: j.auteur,
            canal: j.canal,
            jour: j.jour,
            depart: j.depart,
            lieu_depart: j.lieu_depart,
            retour: j.retour,
            lieu_retour: j.lieu_retour,
            trajet_aller_min: j.trajet_aller_min,
            trajet_retour_min: j.trajet_retour_min,
            pause_min: j.pause_min,
            corrige: j.corrige,
            motifs: j.motifs,
        }
    }
}

/// Le journal de l'appareil. Un seul par appli, partagé entre les écrans.
#[derive(uniffi::Object)]
pub struct Appareil {
    j: Mutex<Journal>,
}

impl Appareil {
    fn j(&self) -> std::sync::MutexGuard<'_, Journal> {
        self.j.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn journees_de(&self, auteur: Option<&str>) -> R<Vec<heures::Journee>> {
        let evs = self.j().evenements()?;
        Ok(heures::journees_effectives(&evs, auteur))
    }
}

#[uniffi::export]
impl Appareil {
    /// Ouvre (ou crée) le journal et la clé de l'appareil dans `dossier`.
    #[uniffi::constructor]
    pub fn ouvrir(dossier: String) -> R<Arc<Self>> {
        let j = Journal::ouvrir(std::path::Path::new(&dossier))?;
        Ok(Arc::new(Self { j: Mutex::new(j) }))
    }

    pub fn cle_publique(&self) -> String {
        self.j().cle_publique()
    }

    pub fn role(&self) -> R<Option<String>> {
        let j = self.j();
        Ok(j.role(&j.cle_publique())?)
    }

    pub fn entreprise(&self) -> R<Option<String>> {
        Ok(self.j().entreprise()?)
    }

    pub fn id_entreprise(&self) -> R<Option<String>> {
        Ok(self.j().id_entreprise()?)
    }

    pub fn attendre_entreprise(&self, id: String) -> R<()> {
        Ok(self.j().attendre_entreprise(&id)?)
    }

    /// Mode autonome : crée l'entreprise sur cet appareil, qui en est le responsable.
    pub fn creer_entreprise(&self, entreprise: String, prenom: String) -> R<()> {
        self.j().creer_entreprise(&entreprise, &prenom)?;
        Ok(())
    }

    pub fn preparer_adhesion(&self, code: String, nom: String) -> R<Envoi> {
        let (charge, sig) = self.j().preparer_adhesion(&code, &nom)?;
        Ok(Envoi { charge, sig })
    }

    pub fn recevoir(&self, lot: Vec<Envoi>) -> R<u32> {
        let lot: Vec<(String, String)> = lot.into_iter().map(|e| (e.charge, e.sig)).collect();
        Ok(self.j().recevoir(&lot)? as u32)
    }

    pub fn confirmer(&self, hash: String) -> R<()> {
        Ok(self.j().confirmer(&hash)?)
    }

    pub fn a_envoyer(&self) -> R<Vec<Envoi>> {
        Ok(self
            .j()
            .a_envoyer()?
            .into_iter()
            .map(|(charge, sig)| Envoi { charge, sig })
            .collect())
    }

    pub fn entete_auth(&self, quoi: String) -> String {
        self.j().entete_auth(&quoi)
    }

    /// Signe, vérifie avec les règles d'admission et ajoute. Renvoie le hash.
    pub fn emettre(&self, type_: String, corps_json: String) -> R<String> {
        let corps =
            serde_json::from_str(&corps_json).map_err(|_| "corps JSON invalide".to_string())?;
        Ok(self.j().emettre(&type_, corps)?)
    }

    /// Tous les événements décodés, en un tableau JSON.
    pub fn evenements_json(&self) -> R<String> {
        Ok(serde_json::Value::Array(self.j().evenements()?).to_string())
    }

    pub fn membres(&self) -> R<Vec<Membre>> {
        Ok(self
            .j()
            .membres()?
            .into_iter()
            .map(|(cle, nom, role)| Membre { cle, nom, role })
            .collect())
    }

    /// Journées de cet appareil, corrections appliquées.
    pub fn mes_journees(&self) -> R<Vec<Journee>> {
        let moi = self.cle_publique();
        Ok(self
            .journees_de(Some(&moi))?
            .into_iter()
            .map(Journee::from)
            .collect())
    }

    /// Journées de toute l'équipe sur un chantier, corrections appliquées.
    pub fn journees_du_canal(&self, canal: String) -> R<Vec<Journee>> {
        Ok(self
            .journees_de(None)?
            .into_iter()
            .filter(|j| j.canal == canal)
            .map(Journee::from)
            .collect())
    }

    /// Totaux des journées de cet appareil dont le départ tombe dans [debut, fin[.
    pub fn mes_totaux(&self, debut: i64, fin: i64) -> R<Totaux> {
        let moi = self.cle_publique();
        let js = self.journees_de(Some(&moi))?;
        let t = heures::totaux(js.iter().filter(|j| j.depart >= debut && j.depart < fin));
        Ok(Totaux {
            sur_site: t.sur_site,
            pause: t.pause,
            trajet_atelier: t.trajet_atelier,
            trajet_domicile: t.trajet_domicile,
            trajet_autre: t.trajet_autre,
        })
    }
}
