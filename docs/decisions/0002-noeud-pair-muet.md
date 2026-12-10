# ADR 0002 : le nœud est un pair muet (format v2)

Date : 2026-12-10. Statut : accepté. Remplace la partie « le code reste vérifié par le pair qui l'a émis » de l'ADR 0001.

## Contexte

En v1, le nœud était l'autorité : il signait l'entreprise et les adhésions, et gardait les codes d'invitation. Créer l'entreprise demandait de lire un code dans la console du nœud. Or la cible est une appli Android en pair à pair, où le nœud d'entreprise n'est qu'un pair parmi d'autres, chargé d'archiver et de relayer.

## Décision

Toute l'autorité vient des appareils ; le nœud vérifie et archive. Format `v: 2` :

- `entreprise` (genèse) : premier événement (seq 0) d'un appareil, corps `{nom, responsable}`. Son auteur devient le premier responsable. Un responsable peut ensuite renommer l'entreprise par un nouvel événement `entreprise`.
- `invitation` : signée par un responsable, corps `{code_hash, role, expire}`, avec `role` parmi `responsable`, `technicien`, `noeud`. Seul le SHA-256 du code entre dans le journal ; le code ne circule que dans le lien ou le QR.
- `membre` : premier événement d'un nouvel appareil, corps `{code, nom}`. Il révèle le code ; tout pair vérifie qu'il correspond à une invitation, non expirée, pas encore utilisée. Le rôle est celui de l'invitation.
- Un membre de rôle `noeud` lit et relaie, mais ne pointe pas.

Rattachement du nœud : il reçoit le code d'une invitation `noeud` par `POINTAGE_INVITATION`. Vierge, il n'accepte qu'un envoi qui commence par une genèse et contient, du même auteur, l'invitation `noeud` de ce code. Il l'enregistre en entier puis signe sa propre adhésion, en une seule transaction. Ensuite il refuse toute autre genèse.

Le lien d'invitation devient `#rejoindre=<code>&e=<id entreprise>&v=2` ; le paramètre `n` (clé du nœud) disparaît, puisque le nœud n'émet plus d'invitation.

## Alternatives écartées

- Code d'installation affiché dans les logs du nœud (v1) : il faut lire la console après le déploiement.
- Premier arrivé : un nœud vierge adopte la première genèse reçue. Plus simple, mais n'importe qui qui atteint le nœud avant l'installateur s'en empare.
- Code d'adoption choisi dans `.env` : sûr, mais un second mécanisme à côté de l'invitation. L'invitation « nœud » couvre le même besoin avec le mécanisme commun.

## Conséquences

- Plus de commandes `init` ni `invite`, plus de code d'installation, plus d'invitations stockées en clair côté nœud.
- Créer l'entreprise et inviter fonctionnent hors ligne ; seule l'adhésion d'un nouvel appareil demande le nœud, car il doit y trouver l'invitation.
- Un journal v1 n'est plus accepté en écriture ; `verifier` relit toujours la v1 (hash, signatures, chaînes).
- Le nœud garde une clé (`noeud.cle`) : c'est son identité de membre.
