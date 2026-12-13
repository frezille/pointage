# Lot 2 de l'ADR 0017 : état dérivé du journal dans le cœur

Encore calculé en Kotlin (android/app/src/main/java/org/pointage/app/Etat.kt, Notifications.kt, NonLus.kt), à descendre dans `pointage-core` pour que l'appli iOS n'ait que ses écrans à écrire :

- Liste des chantiers (ouverts, clôturés, dernière activité), fil d'un chantier, clients connus.
- Invitations en cours (ni expirées, ni annulées, ni utilisées), lien d'invitation et ses paramètres de clé (`k`, `n`, `k0`), code d'invitation (`nouveau_code` existe déjà dans `core::synchro`).
- Rotation de clé après une invitation utilisée ou expirée (`tournerApresInvitation`) : les marqueurs `lien_<empreinte>` et `cle_tournee_<empreinte>` sont encore dans les préférences Android.
- Dernière activité par membre, compte des non-lus, choix et texte des notifications (`nouveauxDesAutres`, `nomChantier`, `apercu`).
- Corps JSON des événements émis (message, photo, clôture, rôle, retrait) : aujourd'hui construits avec org.json.
