# ADR 0010 : rattachement du nœud par QR, dans les 10 minutes après son démarrage

Date : 2026-12-12. Statut : accepté. Amende l'ADR 0002 (le nœud rejoint par une invitation « nœud »).

## Contexte

Pour rattacher un nœud vierge, il fallait créer une invitation « nœud » dans l'appli, recopier son code dans le `.env` (`POINTAGE_INVITATION`), puis relancer le conteneur. Une saisie à la main, sur un autre appareil que le téléphone, pour une PME sans informaticien. La console (ADR 0009) affiche déjà des QR que le téléphone scanne : le rattachement peut suivre le même chemin.

## Décision

1. Tant qu'il est vierge, et seulement dans les 10 minutes qui suivent son démarrage (`serve`), le nœud affiche sur sa page un QR `pointage-noeud:1:<origine>`, où l'origine est l'adresse HTTPS de la page (`https://hôte[:port]`, ou `http://localhost` et `http://127.0.0.1` pour les essais).
2. Le téléphone d'un responsable le scanne (Paramètres, « Scanner le code du nœud »), affiche l'adresse et demande confirmation. Il crée alors une invitation « nœud » ordinaire (valable 10 min, voir l'amendement), et envoie à `POST /api/rattacher` le code et tout son journal.
3. Le nœud fait exactement la même adoption que par le `.env` (`Journal::adopter`) : genèse en tête, invitation « nœud » valable signée par un responsable, chaque événement vérifié. Rien n'est cru sur parole : la seule preuve est le journal signé.
4. Après 10 minutes, ou dès qu'il est rattaché, la route répond 403 ou 409. Redémarrer le nœud rouvre la fenêtre tant qu'il est vierge.
5. Le `.env` reste une voie de secours, sans fenêtre.

## Risques acceptés

- Le premier qui atteint la page d'un nœud vierge pendant la fenêtre peut le rattacher à sa propre entreprise. Le nœud capturé ne contient alors rien de l'entreprise visée : on l'efface et on recommence. La fenêtre de 10 minutes limite l'exposition d'un nœud oublié vierge sur Internet.
- Un faux QR qui pointe vers une autre adresse ferait remettre tout le journal à un serveur tiers. Le téléphone affiche l'adresse avant de l'envoyer et refuse tout ce qui n'est pas HTTPS (sauf localhost) : vérifier l'adresse est la parade. Depuis l'amendement ci-dessous, ce risque se limite à une entreprise qui n'a pas encore de nœud.

## Alternatives écartées

- Code à usage unique imprimé dans les logs du conteneur et saisi dans l'appli : reste une saisie, et demande d'aller lire les logs.
- `.env` seul : la saisie que l'on veut éviter.
- QR sans fenêtre (premier arrivé) : un nœud vierge exposé resterait capturable indéfiniment.

## Amendement du 2026-12-12 : refus quand l'entreprise a déjà un nœud

Constat de l'audit de sécurité : un faux QR « Rattacher ce nœud », scanné et confirmé, faisait remettre tout le journal à un serveur tiers, qui devenait membre « nœud », et le téléphone synchronisait ensuite avec lui.

1. Le téléphone refuse un QR de rattachement dès que l'entreprise compte un membre « nœud » (« Ton entreprise a déjà un nœud. »), au scan et à nouveau avant tout envoi. Le cas réel d'un faux QR, une entreprise déjà équipée, ne fait donc plus rien partir.
2. Remplacer un nœud passe par la restauration de sa sauvegarde (même clé, rien à rattacher) ou, pour un nœud neuf, par une invitation « nœud » explicite mise dans `POINTAGE_INVITATION`.
3. L'invitation créée par le rattachement vaut 10 minutes au lieu d'1 h : le nœud l'utilise aussitôt.

Alternative écartée : mettre l'empreinte de la clé du nœud dans le QR et la faire comparer. Celui qui fabrique un faux QR y met l'empreinte de son propre serveur, ce qui ne prouve rien.

Reste ouvert : un nœud pirate déjà membre ne peut pas encore être exclu (exclusion d'un membre, ADR à venir).

## Amendement du 2026-12-13 : code de rattachement lu dans les logs

Constat de l'audit de sécurité : pendant la fenêtre, n'importe qui atteignant la page d'un nœud vierge pouvait le rattacher à sa propre entreprise (risque accepté plus haut). Validé par l'utilisateur sur maquette, ce point revient sur l'alternative écartée du code dans les logs : la saisie se fait dans la page du nœud, pas dans l'appli.

1. Au démarrage, un nœud vierge tire un code de 6 caractères (alphabet de 32 signes sans 0, O, 1 ni I) et l'écrit dans ses logs. Il n'est écrit nulle part ailleurs.
2. La page du nœud demande ce code avant d'afficher le QR (`GET /api/console/rattachement?origine=…&code=…`, `code_requis` tant qu'il manque).
3. Le QR passe en version 2 : `pointage-noeud:2:<code>:<origine>`. Le téléphone renvoie le code dans `POST /api/rattacher` (`code_noeud`), qui le vérifie avant toute adoption. Le téléphone refuse les QR de version 1.
4. Cinq codes faux, par la page ou par la route, ferment la fenêtre jusqu'au redémarrage.

Alternative écartée : un code saisi dans l'appli au lieu de la page. Le QR le transporte déjà, sans saisie sur le téléphone.
