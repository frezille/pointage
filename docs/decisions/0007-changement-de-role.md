# ADR 0007 : changement de rôle d'un membre

Date : 2026-12-12. Statut : accepté.

## Contexte

Un rôle (technicien, responsable) est fixé par l'invitation et ne pouvait plus changer. Or l'invitation devient un simple QR sans formulaire : on arrive technicien, et le responsable ajuste ensuite le rôle de chacun depuis l'onglet Équipe.

## Décision

1. Nouveau type connu `membre.role` (étage 2 de l'ADR 0003), corps : `membre` (clé publique visée), `role` (`technicien` ou `responsable`), `apercu` (« Marc devient responsable »).
2. Admission : émis seulement par un responsable ; la cible est un membre existant, ni le nœud ni une clé inconnue ; le rôle visé diffère du rôle actuel ; le dernier responsable ne peut pas être rétrogradé (on compte les responsables effectifs).
3. Rôle effectif d'un membre : celui du dernier `membre.role` admis le concernant, sinon celui de son adhésion. Toutes les vérifications de rôle du cœur (écriture, création et clôture de chantier, invitations, corrections d'autrui, changement de rôle, authentification des lectures) utilisent le rôle effectif.
4. `v` ne change pas : un type s'ajoute sans nouvelle version (ADR 0003).

## Alternatives écartées

- Rôle fixé à l'invitation, sans changement : oblige à choisir avant de connaître la personne, et une erreur ne se répare pas.
- Réinviter avec un autre rôle : nouvelle clé, historique séparé, donc feuille d'heures coupée en deux.

## Conséquences

- Le nœud et les téléphones se mettent à jour ensemble : un ancien nœud verrait `membre.role` comme un type inconnu venant d'un responsable, l'archiverait, mais continuerait d'appliquer l'ancien rôle (par exemple en refusant un chantier créé par un technicien promu).
- Le rôle effectif dépend de l'ordre d'admission : deux responsables qui se rétrogradent en même temps sur deux appareils peuvent laisser zéro responsable après synchro (cas rare, non traité).
