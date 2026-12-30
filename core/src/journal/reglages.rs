//! Réglages de synchro de l'appareil (ADR 0017) : adresse du nœud et de la boîte,
//! rangs déjà lus, photos déposées ou expirées. Ce ne sont pas des faits : ils
//! vivent à côté du journal, dans la même base, et une valeur s'y remplace.

use super::*;

/// Table d'une liste de photos tenue par l'appareil.
#[derive(Debug, Clone, Copy)]
pub enum ListePhotos {
    /// Mes photos déjà déposées dans la boîte.
    DeposeesBoite,
    /// Photos purgées par la boîte (ADR 0015) : on ne les lui redemande plus.
    ExpireesBoite,
}

impl ListePhotos {
    fn table(self) -> &'static str {
        match self {
            Self::DeposeesBoite => "photos_boite",
            Self::ExpireesBoite => "photos_expirees_boite",
        }
    }
}

impl Journal {
    pub fn reglage(&self, cle: &str) -> Result<Option<String>, String> {
        self.db
            .query_row("SELECT valeur FROM reglages WHERE cle=?1", [cle], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| e.to_string())
    }

    /// Range une valeur ; `None` l'efface.
    pub fn regler(&self, cle: &str, valeur: Option<&str>) -> Result<(), String> {
        match valeur {
            Some(v) => self.db.execute(
                "INSERT INTO reglages (cle, valeur) VALUES (?1, ?2)
                 ON CONFLICT(cle) DO UPDATE SET valeur=excluded.valeur",
                params![cle, v],
            ),
            None => self.db.execute("DELETE FROM reglages WHERE cle=?1", [cle]),
        }
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    pub fn reglage_nombre(&self, cle: &str) -> Result<i64, String> {
        Ok(self.reglage(cle)?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    pub fn photo_listee(&self, liste: ListePhotos, hash: &str) -> Result<bool, String> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM {} WHERE hash=?1)",
            liste.table()
        );
        self.db
            .query_row(&sql, [hash], |r| r.get(0))
            .map_err(|e| e.to_string())
    }

    pub fn lister_photo(&self, liste: ListePhotos, hash: &str) -> Result<(), String> {
        let sql = format!("INSERT OR IGNORE INTO {} (hash) VALUES (?1)", liste.table());
        self.db
            .execute(&sql, [hash])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Dossier des photos de l'appareil : `<dossier>/fichiers/<sha256>`.
    pub fn dossier_fichiers(&self) -> std::path::PathBuf {
        self.dossier.join("fichiers")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal() -> Journal {
        let d = std::env::temp_dir().join(format!(
            "pointage-reglages-{}",
            hex::encode(aleatoire::<6>())
        ));
        std::fs::create_dir_all(&d).unwrap();
        Journal::ouvrir(&d).unwrap()
    }

    #[test]
    fn reglage_se_remplace_et_s_efface() {
        let j = journal();
        assert_eq!(j.reglage("noeud").unwrap(), None);
        j.regler("noeud", Some("https://exemple.fr")).unwrap();
        j.regler("noeud", Some("https://autre.exemple.fr")).unwrap();
        assert_eq!(
            j.reglage("noeud").unwrap().as_deref(),
            Some("https://autre.exemple.fr")
        );
        j.regler("noeud", None).unwrap();
        assert_eq!(j.reglage("noeud").unwrap(), None);
        assert_eq!(j.reglage_nombre("rang").unwrap(), 0);
        j.regler("rang", Some("42")).unwrap();
        assert_eq!(j.reglage_nombre("rang").unwrap(), 42);
    }

    #[test]
    fn listes_de_photos_en_ajout_seul() {
        let j = journal();
        let h = "a".repeat(64);
        assert!(!j.photo_listee(ListePhotos::ExpireesBoite, &h).unwrap());
        j.lister_photo(ListePhotos::ExpireesBoite, &h).unwrap();
        j.lister_photo(ListePhotos::ExpireesBoite, &h).unwrap();
        assert!(j.photo_listee(ListePhotos::ExpireesBoite, &h).unwrap());
        assert!(!j.photo_listee(ListePhotos::DeposeesBoite, &h).unwrap());
        assert!(
            j.db.execute("DELETE FROM photos_expirees_boite", [])
                .is_err()
        );
    }
}
