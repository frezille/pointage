# Types d'événements

Référence des types du journal (format v2). Les règles d'admission font foi dans `core/src/journal.rs` ; ce fichier les résume. Règles d'évolution : ADR 0003.

## Règles communes (étage 1, tout type)

- Signature Ed25519 valide, chaîne de l'auteur sans trou ni fourche, charge de 64 Ko au plus.
- `corps` est un objet JSON.
- `apercu` (facultatif) : texte de 200 caractères au plus, affiché par un client qui ne connaît pas le type.
- `canal` (s'il est présent) : hash d'un `canal.creation` existant.
- Un type inconnu de ce code est admis sur ces seules règles, s'il vient d'un responsable ou d'un technicien. Il ne crée aucun droit.
- Un type ne change jamais de sens : un changement incompatible prend un nouveau nom (`pointage.journee.2`). Un champ ajouté est facultatif.

## Types connus (étage 2)

| Type | Auteur | Corps |
| --- | --- | --- |
| `entreprise` | genèse, puis responsable | `nom`, `responsable` (genèse) |
| `invitation` | responsable | `code_hash`, `role` (responsable, technicien, noeud), `expire` |
| `invitation.annulation` | responsable | `code_hash` (invitation existante, ni utilisée ni déjà annulée), `apercu` ; ADR 0008 : l'adhésion avec ce code est ensuite refusée |
| `membre` | nouvel appareil | `code`, `nom` |
| `membre.role` | responsable | `membre` (clé visée), `role` (`technicien` ou `responsable`), `apercu` ; ADR 0007 : cible membre existant (pas le nœud), rôle différent, jamais le dernier responsable |
| `membre.exclusion` | responsable | `membre` (clé visée), `seq_max` (dernier numéro de sa chaîne connu, -1 au moins), `motif` (facultatif, 200 caractères), `apercu` ; ADR 0013 : cible membre en place, pas l'émetteur, jamais le dernier responsable ; le nœud peut être retiré. Ensuite, rôle effectif `retire` : ni lecture ni écriture, sa chaîne admise jusqu'à `seq_max` seulement |
| `boite.cle` | responsable | `epoque` (1 à 2^30), `cles` (clé de membre → nouvelle clé de boîte chiffrée pour lui, en hexadécimal), `apercu` ; ADR 0014. Destinataires non vérifiés à l'admission |
| `canal.creation` | responsable | `client`, `site`, `equipement`, `motif`, `equipements` (facultatif) ; ADR 0019 : `equipements` = 1 à 10 noms de 80 caractères au plus, sans doublon (casse et accents ignorés) ; `equipement` reste le texte joint par « · » |
| `canal.modification` | terrain | `canal` (chantier non clôturé), `client` (responsable seulement, 1 à 200 caractères) et/ou `motif` (200 au plus, vide possible), `apercu` ; ADR 0020 : la dernière correction l'emporte |
| `canal.equipement` | terrain | `canal` (chantier non clôturé), `ajoute` (mêmes règles que `equipements`), `apercu` ; ADR 0019 : ajoute des équipements en cours de chantier, sans retrait |
| `canal.cloture`, `canal.reouverture` | responsable | `canal` |
| `pointage` | terrain | `evenement` (7 boutons), `canal`, `lieu` au départ |
| `oubli` | terrain | `evenement`, `heure_reelle`, `motif`, `canal`, `lieu` |
| `pointage.journee` | terrain | voir ci-dessous ; `brouillon` (facultatif) : rattache ce brouillon, une fois (ADR 0018) |
| `pointage.brouillon` | terrain (le sien) | ADR 0018 : corps d'une journée sans `canal`, `note` facultative ; `remplace` (brouillon d'origine ouvert) pour le modifier, avec `annule: true` pour le supprimer |
| `message.texte` | terrain | `canal` (chantier non clôturé), `texte` (1 à 2000 caractères), `apercu` |
| `message.photo` | terrain | `canal` (chantier non clôturé), `fichier` (SHA-256 hex minuscule, 64 car.), `taille` (1 à 5 242 880 octets), `legende` (facultative, 500 car. au plus), `apercu`. Le fichier voyage à part (`PUT /api/fichiers/{hash}`), l'événement ne porte que la référence. |
| `correction` | terrain (le sien) ou responsable | `ref`, `motif`, puis `heure_reelle` ou `annule` (pointage), `remplace` ou `annule` (journée) |

« Terrain » : responsable ou technicien. Le nœud n'écrit que sa propre adhésion.

## `pointage.journee`

Une journée sur un chantier, saisie à la main. Le temps sur site se calcule, il n'est jamais saisi.

```json
{"canal":"<hash>","apercu":"Pointage 7h25 sur site, 07:30 → 17:15","jour":"2026-12-10",
 "depart":{"heure":1797000000000,"lieu":"atelier"},"retour":{"heure":1797035100000,"lieu":"domicile"},
 "trajet_aller_min":45,"trajet_retour_min":50,"pause_min":45,"note":"facultative"}
```

- `heure` en millisecondes ; `lieu` parmi `atelier` (affiché « Dépôt »), `domicile`, `autre`.
- Durées entières de 0 à 1440 min ; le retour suit le départ dans les 24 h ; trajets + pause restent sous l'amplitude.
- Une seule journée non annulée par auteur, jour et chantier : la suivante se fait par `correction`.
- Total des heures = (retour − départ) − pause : tous les trajets (dépôt, domicile, autres) y sont compris, seule la pause est déduite (ADR 0021). Sur site = total − trajets. À l'export, un trajet est qualifié par son lieu : domicile (pas du travail effectif), dépôt (travail effectif), autre (à qualifier).
