//! Interface du cœur pour l'appli Android (ADR 0004). Le HTTP reste côté
//! Kotlin ; ici : identité de l'appareil, journal local, signatures, calculs.
//! Les événements passent en JSON (org.json est fourni par Android).

use pointage_core::boite;
use pointage_core::chantiers;
use pointage_core::clients;
use pointage_core::equipements;
use pointage_core::formulaires;
use pointage_core::heures;
use pointage_core::journal::{self, Journal};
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

/// Un événement scellé pour la boîte aux lettres, avec son hash (pour `marquer_depose`).
#[derive(uniffi::Record)]
pub struct Enveloppe {
    pub hash: String,
    pub octets: Vec<u8>,
}

/// Un fichier scellé pour la boîte : son nom dans la boîte et son enveloppe.
#[derive(uniffi::Record)]
pub struct FichierBoite {
    pub nom: String,
    pub enveloppe: Vec<u8>,
}

/// Bilan d'une lecture de boîte : enveloppes nouvelles, déjà connues, refusées.
#[derive(uniffi::Record)]
pub struct Reception {
    pub nouvelles: u32,
    pub connues: u32,
    pub refusees: u32,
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

/// Un client et ce qu'on sait de lui (ADR 0022).
#[derive(uniffi::Record)]
pub struct ClientResume {
    pub nom: String,
    pub machines: u32,
    pub chantiers: u32,
    pub derniere_ts: i64,
}

/// Dernières valeurs connues d'une machine d'après ses rapports (ADR 0022).
#[derive(uniffi::Record)]
pub struct FicheMachine {
    pub marque: String,
    pub numero_serie: String,
    pub compteur: Option<f64>,
    pub ts: i64,
}

/// Une machine d'un client (ADR 0022).
#[derive(uniffi::Record)]
pub struct MachineResume {
    pub nom: String,
    pub interventions: u32,
    pub derniere_ts: i64,
}

/// Un chantier vu comme une intervention (ADR 0022).
#[derive(uniffi::Record)]
pub struct InterventionResume {
    pub canal: String,
    pub motif: String,
    pub auteur: String,
    pub ts: i64,
    pub cloture: bool,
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

    /// Lot JSON lu sur le nœud : événements entiers et maillons (ADR 0012).
    pub fn recevoir_lot(&self, lot_json: String) -> R<u32> {
        let lot: Vec<serde_json::Value> = serde_json::from_str(&lot_json)
            .map_err(|_| ErreurPointage::from("lot illisible".to_string()))?;
        Ok(self.j().recevoir_lot(&lot)? as u32)
    }

    /// Chantiers clôturés dont des messages sont encore à charger.
    pub fn canaux_en_attente(&self) -> R<Vec<String>> {
        Ok(self.j().canaux_en_attente()?)
    }

    pub fn confirmer(&self, hash: String) -> R<()> {
        Ok(self.j().confirmer(&hash)?)
    }

    /// Tout le journal, pour rattacher un nœud vierge par QR (ADR 0010).
    pub fn journal_complet(&self) -> R<Vec<Envoi>> {
        Ok(self
            .j()
            .journal_complet()?
            .into_iter()
            .map(|(charge, sig)| Envoi { charge, sig })
            .collect())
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

    /// Clé de l'entreprise (32 octets), si cet appareil la connaît (ADR 0006).
    pub fn cle_entreprise(&self) -> R<Option<Vec<u8>>> {
        Ok(self.j().cle_entreprise()?)
    }

    /// Appareil qui rejoint : range la clé lue dans le lien d'invitation.
    pub fn adopter_cle(&self, cle: Vec<u8>) -> R<()> {
        Ok(self.j().adopter_cle(&cle)?)
    }

    /// Identifiant de la boîte aux lettres de l'entreprise (vide sans clé).
    pub fn id_boite(&self) -> R<Option<String>> {
        Ok(self.j().cle_adresse()?.map(|c| boite::id_boite(&c)))
    }

    /// Jeton de dépôt et de lecture de la boîte (vide sans clé).
    pub fn jeton_boite(&self) -> R<Option<String>> {
        Ok(self.j().cle_adresse()?.map(|c| boite::jeton_boite(&c)))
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

    /// Scelle un fichier local (octets de clair, adressé par `hash`) pour la boîte.
    pub fn fichier_pour_boite(&self, hash: String, octets: Vec<u8>) -> R<FichierBoite> {
        let (nom, enveloppe) = self.j().fichier_pour_boite(&hash, &octets)?;
        Ok(FichierBoite { nom, enveloppe })
    }

    /// Nom, dans la boîte, du fichier de ce hash (pour le télécharger).
    pub fn nom_fichier_boite(&self, hash: String) -> R<String> {
        Ok(self.j().nom_fichier_boite(&hash)?)
    }

    /// Ouvre un fichier reçu de la boîte ; erreur si le clair n'a pas ce hash.
    pub fn recevoir_fichier_boite(&self, hash: String, enveloppe: Vec<u8>) -> R<Vec<u8>> {
        Ok(self.j().recevoir_fichier_boite(&hash, &enveloppe)?)
    }

    pub fn marquer_depose(&self, hash: String) -> R<()> {
        Ok(self.j().marquer_depose(&hash)?)
    }

    /// Ouvre des enveloppes lues dans la boîte et les admet une à une. Une
    /// enveloppe connue ou refusée ne bloque pas les suivantes.
    pub fn recevoir_enveloppes(&self, lot: Vec<Vec<u8>>) -> R<Reception> {
        let mut j = self.j();
        let mut r = Reception {
            nouvelles: 0,
            connues: 0,
            refusees: 0,
        };
        for octets in lot {
            match j.recevoir_enveloppe(&octets)? {
                journal::Reception::Nouvelle => r.nouvelles += 1,
                journal::Reception::Connue => r.connues += 1,
                journal::Reception::Refusee => r.refusees += 1,
            }
        }
        j.reessayer_en_attente()?;
        Ok(r)
    }

    /// Événements reçus de la boîte mais pas encore admissibles.
    pub fn en_attente(&self) -> R<u32> {
        Ok(self.j().en_attente()?)
    }

    /// Sans nœud : écrit l'adhésion de cet appareil une fois l'historique reçu.
    pub fn adherer(&self, code: String, nom: String) -> R<()> {
        Ok(self.j().adherer(&code, &nom)?)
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

    /// Époque de la clé courante (0 sans rotation).
    pub fn epoque_courante(&self) -> R<u32> {
        Ok(self.j().epoque_courante()?)
    }

    /// Clé d'époque 0, qui donne l'adresse de la boîte (lien d'invitation).
    pub fn cle_adresse(&self) -> R<Option<Vec<u8>>> {
        Ok(self.j().cle_adresse()?)
    }

    /// Appareil qui rejoint avec un lien d'époque > 0 : clé d'adresse et clé courante.
    pub fn adopter_cles(&self, adresse: Vec<u8>, epoque: u32, courante: Vec<u8>) -> R<()> {
        Ok(self.j().adopter_cles(&adresse, epoque, &courante)?)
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

    /// Modèles de formulaire fournis, en JSON (ADR 0022).
    pub fn formulaires_disponibles(&self) -> Vec<String> {
        formulaires::modeles()
            .iter()
            .map(|m| m.to_string())
            .collect()
    }

    /// Un modèle de formulaire par id et version (la dernière si absente), en JSON.
    pub fn modele_formulaire(&self, id: String, version: Option<u32>) -> Option<String> {
        formulaires::modele(&id, version).map(|m| m.to_string())
    }

    /// Envoie un formulaire rempli dans le fil : `valeurs` est un objet JSON indexé
    /// par id de champ ; le cœur le contrôle contre le modèle (ADR 0022).
    pub fn envoyer_formulaire(
        &self,
        canal: String,
        modele: String,
        machine: Option<String>,
        valeurs: String,
    ) -> R<String> {
        let v: serde_json::Value =
            serde_json::from_str(&valeurs).map_err(|e| ErreurPointage::from(e.to_string()))?;
        let corps = formulaires::corps_reponse(&canal, &modele, machine.as_deref(), &v)
            .map_err(ErreurPointage::from)?;
        Ok(self.j().emettre("formulaire.reponse", corps)?)
    }

    /// Tous les clients avec leurs machines et chantiers (ADR 0022).
    pub fn clients(&self) -> R<Vec<ClientResume>> {
        Ok(clients::clients(&self.j().evenements()?)
            .into_iter()
            .map(|c| ClientResume {
                nom: c.nom,
                machines: c.machines,
                chantiers: c.chantiers,
                derniere_ts: c.derniere_ts,
            })
            .collect())
    }

    /// Machines d'un client, la plus récemment visitée d'abord (ADR 0022).
    pub fn machines_du_client(&self, client: String) -> R<Vec<MachineResume>> {
        Ok(
            clients::machines_du_client(&self.j().evenements()?, &client)
                .into_iter()
                .map(|m| MachineResume {
                    nom: m.nom,
                    interventions: m.interventions,
                    derniere_ts: m.derniere_ts,
                })
                .collect(),
        )
    }

    /// Marque, n° de série et compteur connus d'une machine (ADR 0022).
    pub fn fiche_machine(&self, client: String, machine: String) -> R<FicheMachine> {
        let f = clients::fiche_machine(&self.j().evenements()?, &client, &machine);
        Ok(FicheMachine {
            marque: f.marque,
            numero_serie: f.numero_serie,
            compteur: f.compteur,
            ts: f.ts,
        })
    }

    /// Interventions d'un client, ou d'une de ses machines, récentes d'abord (ADR 0022).
    pub fn interventions(
        &self,
        client: String,
        machine: Option<String>,
    ) -> R<Vec<InterventionResume>> {
        Ok(
            clients::interventions(&self.j().evenements()?, &client, machine.as_deref())
                .into_iter()
                .map(|i| InterventionResume {
                    canal: i.canal,
                    motif: i.motif,
                    auteur: i.auteur,
                    ts: i.ts,
                    cloture: i.cloture,
                })
                .collect(),
        )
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
