# ADR 0012 : messages des chantiers clôturés chargés à la demande

Date : 2026-12-12. Statut : accepté. Complète l'ADR 0005 (un appareil reçoit l'historique par le nœud) et l'ADR 0011.

## Contexte

Un nouvel inscrit reçoit tout l'historique de l'entreprise. Les photos des chantiers clôturés ne sont déjà plus chargées d'office (ADR 0011) ; restent les messages. Or les chaînes de signature sont par auteur et traversent les chantiers : on ne peut pas simplement sauter un événement sans rompre la chaîne, et les heures, les rôles et les invitations ont besoin de tous leurs événements.

## Décision

1. Ne sont différés que les `message.*` d'un chantier clôturé au moment de la lecture. Pointages, corrections, rôles, invitations et tout type inconnu arrivent toujours en entier.
2. À leur place, le nœud envoie un maillon : `{hash, auteur, seq, prec, type, canal}`. Seulement si l'auteur a un événement suivant : son `prec`, signé, fixe alors le hash du maillon. Le dernier événement d'une chaîne n'est jamais différé.
3. L'appareil pose le maillon s'il prolonge exactement la chaîne connue de l'auteur (seq + 1, même prec), et lui réserve son rang. La chaîne reste vérifiable de bout en bout : `verifier_tout` traverse les maillons.
4. Le contenu arrive plus tard (ouverture du fil, `GET /api/evenements/canal/{canal}`, ou la boîte) : SHA-256, signature, auteur, seq, prec, type et canal doivent correspondre au maillon. Les règles d'admission du type ne sont pas rejouées : le nœud les a appliquées à l'époque, et un chantier clôturé refuserait aujourd'hui un message pourtant légitime hier. L'événement prend le rang réservé : l'ordre du journal ne change pas.
5. Rattrapage : sur un réseau non facturé à l'usage, l'appli charge en fond un chantier en attente par synchro. Le nœud ne peut donc pas cacher durablement un pointage derrière un faux type « message ».
6. Un appareil qui a des maillons en attente ne peut pas rattacher un nœud (ADR 0010) : le journal remis doit être complet.
7. Option demandée par l'appareil (`GET /api/evenements?differer=1`) : un ancien appareil ou le nœud reçoivent tout, comme avant. Le format du journal (v) ne change pas.

## Limites

- Seule la voie du nœud en profite. La boîte est chiffrée de bout en bout et ne sait pas à quel chantier appartient une enveloppe ; l'écrire en clair révélerait l'activité de l'entreprise à l'hébergeur de la boîte.
- Un maillon ne prouve pas son type avant d'être comblé : c'est le rattrapage qui le vérifie.

## Alternatives écartées

- Ne rien différer : simple, mais l'historique complet à chaque inscription.
- Sauter des événements sans maillon : chaînes rompues, `verifier_tout` impossible, admission des suivants bloquée.
- Points de contrôle signés par le nœud : le nœud deviendrait une autorité, contraire à l'ADR 0002 (pair muet).
