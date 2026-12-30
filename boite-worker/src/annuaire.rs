//! Annuaire : compte les boîtes, pour refuser la création de la (N+1)e (équivalent de
//! POINTAGE_BOITE_MAX de la boîte Docker). Un seul objet, sollicité seulement au
//! premier dépôt d'une boîte.

use worker::*;

#[durable_object]
pub struct Annuaire {
    sql: SqlStorage,
}

impl DurableObject for Annuaire {
    fn new(state: State, _env: Env) -> Self {
        let sql = state.storage().sql();
        sql.exec(
            "CREATE TABLE IF NOT EXISTS boites (id TEXT PRIMARY KEY, cree_le INTEGER NOT NULL)",
            None,
        )
        .expect("créer la table des boîtes");
        Self { sql }
    }

    /// `/inscrire?id=…&max=N` : 200 si la boîte est (ou vient d'être) inscrite, 507 au-delà de N.
    async fn fetch(&self, req: Request) -> Result<Response> {
        let url = req.url()?;
        let param = |nom: &str| {
            url.query_pairs()
                .find(|(k, _)| k == nom)
                .map(|(_, v)| v.to_string())
        };
        let (Some(id), Some(max)) = (
            param("id"),
            param("max").and_then(|m| m.parse::<i64>().ok()),
        ) else {
            return Response::error("requête invalide", 400);
        };
        let existe: i64 = self
            .sql
            .exec(
                "SELECT COUNT(*) FROM boites WHERE id = ?",
                vec![id.clone().into()],
            )?
            .raw()
            .next()
            .transpose()?
            .and_then(|l| match l.first() {
                Some(SqlStorageValue::Integer(n)) => Some(*n),
                _ => None,
            })
            .unwrap_or(0);
        if existe > 0 {
            return Response::ok("ok");
        }
        let total: i64 = self
            .sql
            .exec("SELECT COUNT(*) FROM boites", None)?
            .raw()
            .next()
            .transpose()?
            .and_then(|l| match l.first() {
                Some(SqlStorageValue::Integer(n)) => Some(*n),
                _ => None,
            })
            .unwrap_or(0);
        if total >= max {
            return Response::error("trop de boîtes", 507);
        }
        self.sql.exec(
            "INSERT INTO boites (id, cree_le) VALUES (?, ?)",
            vec![id.into(), (Date::now().as_millis() as i64).into()],
        )?;
        Response::ok("ok")
    }
}
