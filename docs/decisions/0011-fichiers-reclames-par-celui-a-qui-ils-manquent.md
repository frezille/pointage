# ADR 0011 : les fichiers sont réclamés par le pair à qui ils manquent

Date : 2026-12-12. Statut : accepté.

## Contexte

Un événement `message.photo` ne porte que le SHA-256 de la photo ; le fichier voyage à part. Jusqu'ici, chaque téléphone poussait au nœud ses propres photos, une fois, et retenait lesquelles il avait envoyées. Deux trous en sont sortis : une photo arrivée par la boîte aux lettres (d'un appareil qui ne parle pas au nœud) n'atteignait jamais le nœud, et un nœud rattaché après coup (ADR 0010) héritait d'une liste qui les disait déjà envoyées. Par ailleurs, un nouvel inscrit téléchargeait toutes les photos de l'entreprise, chantiers clos compris.

## Décision

1. C'est celui à qui il manque un fichier qui le réclame (« je veux »). Tout pair qui l'a le donne (« j'ai »), quel qu'en soit l'auteur : le SHA-256 prouve le contenu, l'auteur ne compte pas.
2. Nœud : `GET /api/fichiers/manquants` (signé par un membre) liste les fichiers cités par le journal et absents de son disque, 500 au plus par réponse. À chaque synchro, l'appareil dépose par `PUT /api/fichiers/{hash}` ceux qu'il possède. L'appareil ne retient plus rien.
3. Le nœud, archive de l'entreprise, réclame tout. Un appareil télécharge d'office les photos des chantiers ouverts ; celles d'un chantier clôturé seulement quand on ouvre son fil.
4. Les événements, eux, restent tous synchronisés : les heures, les rôles et la vérification des chaînes par auteur en ont besoin (voir docs/backlog/synchro-partielle.md).
5. Le même échange servira entre téléphones en pair à pair : chaque pair annonce ses manquants, les autres y répondent.

## Alternatives écartées

- Le nœud lit la boîte aux lettres (il reçoit la clé de groupe) : amende l'ADR 0006 et la rotation des clés, pour un gain qui ne vaut que pour le nœud.
- Liste « déjà envoyées » tenue par l'appareil, par nœud : chaque appareil devine ce que l'autre a ; un nœud restauré d'une sauvegarde sans ses fichiers resterait troué.
