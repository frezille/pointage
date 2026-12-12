# ADR 0008 : annulation d'une invitation

Date : 2026-12-12. Statut : accepté.

## Contexte

Une invitation reste valable 72 h. Un lien partagé par erreur ne pouvait pas être retiré : quiconque le recevait pouvait rejoindre l'entreprise.

## Décision

1. Nouveau type connu `invitation.annulation` (étage 2 de l'ADR 0003), corps : `code_hash` (celui de l'invitation visée), `apercu` (« Invitation annulée »).
2. Admission : émis seulement par un responsable (rôle effectif, ADR 0007) ; le `code_hash` désigne une invitation existante, pas déjà utilisée par une adhésion, pas déjà annulée.
3. Effet : une adhésion `membre` dont le code correspond à une invitation annulée est refusée (« invitation annulée »), comme une invitation expirée.
4. `v` ne change pas (ADR 0003).

## Alternative écartée

- Masquer l'invitation sur le téléphone du responsable : le code resterait valable 72 h pour quiconque le détient.

## Conséquences

- Le nœud et les téléphones se mettent à jour ensemble : un ancien code verrait le type comme inconnu, l'archiverait, mais continuerait d'admettre l'adhésion.
- Limite : l'effet dépend de l'ordre d'admission. Un appareil qui reçoit l'adhésion avant l'annulation (hors ligne) l'admet déjà ; il refuse ensuite l'annulation (« invitation déjà utilisée »). L'appareil qui reçoit l'annulation d'abord refuse l'adhésion. Les appareils peuvent donc diverger sur ce membre ; le cas n'est pas traité, le nœud, qui tranche en premier pour l'équipe, fait référence en pratique.
