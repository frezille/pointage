# ADR 0010 : rattachement du nœud par QR, dans les 10 minutes après son démarrage

Date : 2026-12-12. Statut : accepté. Amende l'ADR 0002 (le nœud rejoint par une invitation « nœud »).

## Contexte

Pour rattacher un nœud vierge, il fallait créer une invitation « nœud » dans l'appli, recopier son code dans le `.env` (`POINTAGE_INVITATION`), puis relancer le conteneur. Une saisie à la main, sur un autre appareil que le téléphone, pour une PME sans informaticien. La console (ADR 0009) affiche déjà des QR que le téléphone scanne : le rattachement peut suivre le même chemin.

## Décision

1. Tant qu'il est vierge, et seulement dans les 10 minutes qui suivent son démarrage (`serve`), le nœud affiche sur sa page un QR `pointage-noeud:1:<origine>`, où l'origine est l'adresse HTTPS de la page (`https://hôte[:port]`, ou `http://localhost` et `http://127.0.0.1` pour les essais).
2. Le téléphone d'un responsable le scanne (Paramètres, « Scanner le code du nœud »), affiche l'adresse et demande confirmation. Il crée alors une invitation « nœud » ordinaire (valable 1 h), et envoie à `POST /api/rattacher` le code et tout son journal.
3. Le nœud fait exactement la même adoption que par le `.env` (`Journal::adopter`) : genèse en tête, invitation « nœud » valable signée par un responsable, chaque événement vérifié. Rien n'est cru sur parole : la seule preuve est le journal signé.
4. Après 10 minutes, ou dès qu'il est rattaché, la route répond 403 ou 409. Redémarrer le nœud rouvre la fenêtre tant qu'il est vierge.
5. Le `.env` reste une voie de secours, sans fenêtre.

## Risques acceptés

- Le premier qui atteint la page d'un nœud vierge pendant la fenêtre peut le rattacher à sa propre entreprise. Le nœud capturé ne contient alors rien de l'entreprise visée : on l'efface et on recommence. La fenêtre de 10 minutes limite l'exposition d'un nœud oublié vierge sur Internet.
- Un faux QR qui pointe vers une autre adresse ferait remettre tout le journal à un serveur tiers. Le téléphone affiche l'adresse avant de l'envoyer et refuse tout ce qui n'est pas HTTPS (sauf localhost) : vérifier l'adresse est la parade.

## Alternatives écartées

- Code à usage unique imprimé dans les logs du conteneur et saisi dans l'appli : reste une saisie, et demande d'aller lire les logs.
- `.env` seul : la saisie que l'on veut éviter.
- QR sans fenêtre (premier arrivé) : un nœud vierge exposé resterait capturable indéfiniment.
