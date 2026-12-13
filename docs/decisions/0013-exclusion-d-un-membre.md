# ADR 0013 : exclusion d'un membre

Date : 2026-12-12. Statut : accepté (2026-12-13).

## Contexte

Un membre ne peut pas être retiré. Un téléphone perdu ou volé, un salarié qui part, ou un faux nœud rattaché par erreur (ADR 0010) gardent à vie la lecture de tout le journal, le droit d'y écrire et la clé de la boîte aux lettres. Le changement de rôle (ADR 0007) ne fait que rétrograder. Constat de l'audit de sécurité du 2026-12-12.

## Décision

1. Nouveau type connu `membre.exclusion` (étage 2 de l'ADR 0003), corps : `membre` (clé publique visée), `seq_max` (dernier numéro de la chaîne du membre que le responsable connaît au moment de signer, ou -1), `motif` (facultatif, 200 caractères au plus), `apercu` (« Marc a été retiré de l'équipe »).
2. Admission : émis seulement par un responsable ; la cible est un membre existant, pas déjà exclu, pas l'émetteur lui-même ; le dernier responsable ne peut pas être exclu ; `seq_max` est un entier au moins égal à -1. Le nœud peut être exclu (faux nœud, nœud remplacé).
3. Effet, identique sur le nœud et sur chaque téléphone, quel que soit l'ordre d'arrivée :
   - un événement de l'exclu est admis seulement si son `seq` est inférieur ou égal à `seq_max`. Ses pointages faits hors ligne avant l'exclusion et connus du responsable restent donc acceptés, tout ce qu'il signe ensuite est refusé ;
   - son rôle effectif devient « aucun » : `authentifier` le refuse (lecture du journal, fichiers, console), il ne peut plus inviter, pointer ni écrire ;
   - une session de console ouverte par lui se ferme au premier appel (déjà le cas quand le rôle tombe).
4. L'exclusion est définitive : il n'existe pas de réintégration. Revenir, c'est une nouvelle invitation, donc une nouvelle clé.
5. Un index dérivé `exclus(cle, seq_max)` s'ajoute à `membres`, comme `invitations_annulees` (ADR 0008). La ligne du membre reste : son nom et ses heures passées restent lisibles dans l'historique et les exports.
6. Si l'entreprise utilise une boîte aux lettres, l'exclusion déclenche une rotation de la clé de boîte (ADR 0014).
7. `v` ne change pas : un type s'ajoute sans nouvelle version (ADR 0003).
8. Écrans (maquette validée le 2026-12-13) : dans l'onglet Équipe, la feuille d'un membre (et celle du nœud, désormais touchable) propose « Retirer de l'équipe » (« Retirer le nœud ») aux responsables, avec une confirmation ; le membre passe ensuite dans une section « Retirés ». La console le montre en dernier, estompé, avec le badge « Retiré ».

## Alternatives écartées

- Réutiliser `membre.role` avec un rôle « exclu » : un rôle se change dans les deux sens, alors qu'une exclusion est définitive, et il faut `seq_max` pour que tous les pairs tranchent pareil.
- Exclure à partir de l'heure de réception : l'heure de réception diffère d'un pair à l'autre (nœud, boîte, téléphone), les journaux divergeraient. `seq_max` est signé et identique pour tous.
- Exclure à partir de l'heure `ts` des événements : elle vient du téléphone de l'exclu, qui peut l'antidater.
- Liste de clés interdites dans la configuration du nœud : contredit l'ADR 0002 (toute autorité vient des appareils) et ne protège pas les autres téléphones.

## Conséquences

- Le nœud et les téléphones se mettent à jour ensemble. Un ancien nœud archive `membre.exclusion` comme un type inconnu venant d'un responsable, mais continue de servir l'exclu.
- Des événements de l'exclu de numéro supérieur à `seq_max`, déjà admis par un pair avant de recevoir l'exclusion, restent dans son journal (ajout seul) : l'admission les a vérifiés, mais ils ne comptent plus. Le calcul des heures et la console ignorent les événements d'un exclu au-delà de `seq_max`.
- Ce que l'exclu a déjà téléchargé reste sur son téléphone : aucune exclusion ne peut l'effacer.
- Deux responsables qui s'excluent l'un l'autre en même temps sur deux appareils hors ligne : la règle « pas le dernier responsable » est vérifiée à l'admission, dans l'ordre de chaque pair. Cas rare, non traité, comme pour l'ADR 0007.
