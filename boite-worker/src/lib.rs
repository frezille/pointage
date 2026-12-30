//! Boîte aux lettres chiffrée (ADR 0006) sur un Worker Cloudflare (ADR 0023).
//! Même protocole HTTP que la boîte Docker, sans attente longue ni réveils : le
//! serveur indique aux téléphones, par `x-pointage-delai`, quand revenir.
//! Un Durable Object SQLite par boîte ; un annuaire compte les boîtes.

mod annuaire;
mod boite;
pub mod regles;

use worker::*;

pub use annuaire::Annuaire;
pub use boite::Boite;

fn erreur(code: u16, message: &str) -> Result<Response> {
    Ok(Response::from_json(&serde_json::json!({ "erreur": message }))?.with_status(code))
}

/// Le Worker ne fait que router : tout le travail (et les écritures) est dans l'objet
/// de la boîte, ce qui garde le calcul par requête très en dessous de 10 ms.
#[event(fetch)]
async fn main(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let chemin = req.url()?.path().to_string();
    let mut segments = chemin.trim_start_matches('/').split('/');
    if segments.next() != Some("boite") {
        return erreur(404, "introuvable");
    }
    let Some(id) = segments.next().filter(|s| regles::id_valide(s)) else {
        return erreur(400, "identifiant de boîte invalide");
    };
    // Un corps trop gros est refusé ici, avant d'être passé à l'objet : répondre
    // pendant que le corps arrive encore ferait échouer la connexion.
    let annonce = req
        .headers()
        .get("content-length")?
        .and_then(|v| v.parse::<usize>().ok());
    if annonce.is_some_and(|n| n > regles::ENVELOPPE_MAX) {
        return erreur(400, "enveloppe invalide");
    }
    env.durable_object("BOITE")?
        .id_from_name(id)?
        .get_stub()?
        .fetch_with_request(req)
        .await
}
