//! Interface du cœur pour les applis (ADR 0004, 0017) : identité de l'appareil,
//! journal local, signatures, calculs, et dans `reseau` la synchro et les autres
//! échanges réseau. Le système ne fournit que le transport HTTP.
//! Les événements passent en JSON (org.json est fourni par Android).

mod reseau;

use pointage_core::boite;
use pointage_core::chantiers;
use pointage_core::equipements;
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

/// Une exception imprévue levée par le code natif (transport) devient un refus lisible.
impl From<uniffi::UnexpectedUniFFICallbackError> for ErreurPointage {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        ErreurPointage::Refus { detail: e.reason }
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

/// Un événement scellé pour la boîte aux lettres, avec son hash (pour `marquer_depose`).
#[derive(uniffi::Record)]
pub struct Enveloppe {
    pub hash: String,
    pub octets: Vec<u8>,
}

#[derive(uniffi::Record)]
pub struct Membre {
    pub cle: String,
    pub nom: String,
    /// Rôle effectif (ADR 0007).
    pub role: String,
    /// Date d'adhésion, ms depuis 1970.
    pub depuis: i64,
    /// Date du retrait (ADR 0013), si le membre a été retiré.
    pub retire_le: Option<i64>,
    /// Rôle tenu avant le retrait (« noeud » pour un nœud retiré).
    pub role_avant: Option<String>,
}

/// Fiche d'un chantier, corrections appliquées (ADR 0019, ADR 0020).
#[derive(uniffi::Record)]
pub struct FicheChantier {
    pub client: String,
    pub motif: String,
    pub equipements: Vec<String>,
}

/// Un équipement connu chez un client (ADR 0019).
#[derive(uniffi::Record)]
pub struct EquipementConnu {
    pub nom: String,
    /// Nombre de chantiers du client qui le portent.
    pub chantiers: u32,
}

/// Propositions pendant la saisie d'un équipement.
#[derive(uniffi::Record)]
pub struct SuggestionsEquipements {
    pub connus: Vec<EquipementConnu>,
    /// La saisie, si elle deviendra une étiquette nouvelle.
    pub nouveau: Option<String>,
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
    /// Retour − départ − pause : tous trajets compris.
    pub total_min: i64,
    pub sur_site_min: i64,
    pub corrige: bool,
    pub motifs: Vec<String>,
    /// Pointage brouillon pas encore rattaché (ADR 0018) : `canal` est vide.
    pub brouillon: bool,
    pub note: String,
}

#[derive(uniffi::Record)]
pub struct Totaux {
    /// Total des heures, trajets compris, pauses déduites.
    pub total: i64,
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
            total_min: j.total_min(),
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
            brouillon: j.brouillon,
            note: j.note,
        }
    }
}

/// Le journal de l'appareil. Un seul par appli, partagé entre les écrans.
#[derive(uniffi::Object)]
pub struct Appareil {
    j: Mutex<Journal>,
    /// Porte les requêtes que le cœur construit (ADR 0017).
    transport: Arc<dyn reseau::Transport>,
    /// Une seule synchro à la fois par appareil ouvert.
    synchro: Mutex<()>,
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
    pub fn ouvrir(dossier: String, transport: Arc<dyn reseau::Transport>) -> R<Arc<Self>> {
        let mut j = Journal::ouvrir(std::path::Path::new(&dossier))?;
        // Adhésion interrompue : la genèse attendue est gardée dans les réglages.
        if let Some(id) = j.reglage(pointage_core::synchro::reglage::ENTREPRISE_ATTENDUE)? {
            j.attendre_entreprise(&id)?;
        }
        Ok(Arc::new(Self {
            j: Mutex::new(j),
            transport,
            synchro: Mutex::new(()),
        }))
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

    /// Mode autonome : crée l'entreprise sur cet appareil, qui en est le responsable.
    pub fn creer_entreprise(&self, entreprise: String, prenom: String) -> R<()> {
        self.j().creer_entreprise(&entreprise, &prenom)?;
        Ok(())
    }

    /// Chantiers clôturés dont des messages sont encore à charger.
    pub fn canaux_en_attente(&self) -> R<Vec<String>> {
        Ok(self.j().canaux_en_attente()?)
    }

    pub fn a_envoyer(&self) -> R<Vec<Envoi>> {
        Ok(self
            .j()
            .a_envoyer()?
            .into_iter()
            .map(|(charge, sig)| Envoi { charge, sig })
            .collect())
    }

    /// Hash de mes événements déjà confirmés par le nœud ou déposés dans la boîte.
    pub fn statuts_envoi(&self) -> R<Vec<String>> {
        Ok(self.j().envoyes()?)
    }

    /// Identifiant de la boîte aux lettres de l'entreprise (vide sans clé).
    pub fn id_boite(&self) -> R<Option<String>> {
        Ok(self.j().cle_adresse()?.map(|c| boite::id_boite(&c)))
    }

    /// Événements pas encore déposés, déjà chiffrés, dans l'ordre du journal.
    pub fn a_deposer(&self) -> R<Vec<Enveloppe>> {
        Ok(self
            .j()
            .a_deposer()?
            .into_iter()
            .map(|(hash, octets)| Enveloppe { hash, octets })
            .collect())
    }

    /// Événements reçus de la boîte mais pas encore admissibles.
    pub fn en_attente(&self) -> R<u32> {
        Ok(self.j().en_attente()?)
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
        let j = self.j();
        let mut sortie = vec![];
        for (cle, nom, role, depuis) in j.membres()? {
            let retrait = j.retrait(&cle)?;
            sortie.push(Membre {
                retire_le: retrait.as_ref().map(|r| r.0),
                role_avant: retrait.map(|r| r.2),
                cle,
                nom,
                role,
                depuis,
            });
        }
        Ok(sortie)
    }

    /// Dernier numéro de la chaîne d'un membre connu ici, -1 si aucun : le
    /// `seq_max` d'un retrait (ADR 0013).
    pub fn dernier_seq(&self, cle: String) -> R<i64> {
        Ok(self.j().dernier_seq(&cle)?)
    }

    /// Responsable : tire et remet la clé de l'époque suivante (ADR 0014).
    pub fn tourner_cle(&self) -> R<String> {
        Ok(self.j().tourner_cle()?)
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

    /// Rattache un de mes brouillons ouverts à un chantier (ADR 0018) : publie
    /// la journée correspondante. Renvoie son hash.
    pub fn rattacher_brouillon(&self, brouillon: String, canal: String) -> R<String> {
        let moi = self.cle_publique();
        let b = self
            .journees_de(Some(&moi))?
            .into_iter()
            .find(|j| j.brouillon && j.hash == brouillon)
            .ok_or("brouillon inconnu".to_string())?;
        Ok(self
            .j()
            .emettre("pointage.journee", b.corps_rattachement(&canal))?)
    }

    /// Supprime un de mes brouillons : un brouillon qui l'annule, rien ne s'efface.
    pub fn supprimer_brouillon(&self, brouillon: String) -> R<String> {
        let corps = serde_json::json!({"remplace": brouillon, "annule": true, "apercu": "Brouillon supprimé"});
        Ok(self.j().emettre("pointage.brouillon", corps)?)
    }

    /// Fiche de chaque chantier (hash → client, motif, équipements), anciens chantiers compris.
    pub fn fiches_chantiers(&self) -> R<std::collections::HashMap<String, FicheChantier>> {
        Ok(chantiers::fiches(&self.j().evenements()?)
            .into_iter()
            .map(|(h, f)| {
                let fiche = FicheChantier {
                    client: f.client,
                    motif: f.motif,
                    equipements: f.equipements,
                };
                (h, fiche)
            })
            .collect())
    }

    /// Clients connus, corrections comprises, sans doublon, le plus récent d'abord.
    pub fn clients_connus(&self) -> R<Vec<String>> {
        Ok(chantiers::clients_connus(&self.j().evenements()?))
    }

    /// Corrige le client (responsable) ou le motif d'un chantier ouvert (ADR 0020).
    pub fn modifier_chantier(
        &self,
        canal: String,
        client: Option<String>,
        motif: Option<String>,
    ) -> R<String> {
        let corps = chantiers::corps_modification(&canal, client.as_deref(), motif.as_deref());
        Ok(self.j().emettre("canal.modification", corps)?)
    }

    /// Équipements du client qui contiennent la saisie, et l'étiquette nouvelle éventuelle.
    pub fn suggestions_equipements(
        &self,
        client: String,
        saisie: String,
        deja: Vec<String>,
    ) -> R<SuggestionsEquipements> {
        let s = equipements::suggestions(&self.j().evenements()?, &client, &saisie, &deja);
        Ok(SuggestionsEquipements {
            connus: s
                .connus
                .into_iter()
                .map(|c| EquipementConnu {
                    nom: c.nom,
                    chantiers: c.chantiers,
                })
                .collect(),
            nouveau: s.nouveau,
        })
    }

    /// Liste d'étiquettes après l'ajout de la saisie (nettoyée, sans doublon, 10 au plus).
    pub fn ajouter_etiquette(
        &self,
        client: String,
        liste: Vec<String>,
        saisie: String,
    ) -> R<Vec<String>> {
        Ok(equipements::ajouter(
            &self.j().evenements()?,
            &client,
            &liste,
            &saisie,
        ))
    }

    /// Crée un chantier. Renvoie son hash.
    pub fn creer_chantier(
        &self,
        client: String,
        equipements: Vec<String>,
        motif: String,
    ) -> R<String> {
        let corps = equipements::corps_creation(&client, &equipements, &motif);
        Ok(self.j().emettre("canal.creation", corps)?)
    }

    /// Ajoute des équipements à un chantier ouvert (technicien ou responsable).
    pub fn ajouter_equipements(&self, canal: String, noms: Vec<String>) -> R<String> {
        let corps = equipements::corps_ajout(&canal, &noms);
        Ok(self.j().emettre("canal.equipement", corps)?)
    }

    /// Totaux des journées de cet appareil dont le jour (AAAA-MM-JJ) tombe dans
    /// [du, au[ : le même critère que les lignes affichées et exportées.
    pub fn mes_totaux(&self, du: String, au: String) -> R<Totaux> {
        let moi = self.cle_publique();
        let js = self.journees_de(Some(&moi))?;
        let t = heures::totaux(
            js.iter()
                .filter(|j| j.jour.as_str() >= du.as_str() && j.jour.as_str() < au.as_str()),
        );
        Ok(Totaux {
            total: t.total,
            sur_site: t.sur_site,
            pause: t.pause,
            trajet_atelier: t.trajet_atelier,
            trajet_domicile: t.trajet_domicile,
            trajet_autre: t.trajet_autre,
        })
    }
}
