# ADR 0015 : boîte à mémoire courte pour les fichiers, et métriques agrégées

Date : 2026-12-13. Statut : accepté.

## Contexte

La boîte aux lettres (ADR 0006) garde tout, en ajout seul. Les photos en font l'essentiel du volume (estimation : de l'ordre de 95 %, NON VÉRIFIÉ sur une boîte réelle), alors qu'elles ne servent que quelques jours : ensuite le nœud ou les téléphones les ont. L'opérateur d'une boîte n'a par ailleurs aucune métrique. Un relais sans stockage a été étudié et écarté (voir Alternatives).

## Décision

- Les enveloppes d'événements restent stockées sans limite de temps, en ajout seul. Elles pèsent peu et portent le hors-ligne d'abord et l'arrivée d'un nouveau membre.
- Les fichiers expirent N jours après leur dépôt : POINTAGE_BOITE_FICHIERS_JOURS, 30 par défaut, 0 = jamais. La boîte purge toutes les heures. La table `fichiers` perd son trigger contre DELETE (celui contre UPDATE reste) ; seule la purge supprime. Le nom d'un fichier purgé est gardé dans `fichiers_expires` : une lecture répond alors 410, distinct du 404 « pas encore déposé ». Un nouveau dépôt du même nom est accepté et repart pour N jours.
- Les fichiers déposés avant cette décision prennent comme date de dépôt celle de la migration : rien n'expire avant N jours.
- Sur un 410, l'appli retient la photo comme expirée dans la boîte et ne la redemande plus là ; elle reste attendue du nœud s'il y en a un.
- L'appli continue de déposer ses photos dans la boîte même quand elle connaît un nœud : un collègue qui a rejoint par lien de boîte ne connaît pas l'adresse du nœud, et ne recevrait jamais la photo.
- Métriques : `GET /metrics` au format texte Prometheus, sur une adresse à part (POINTAGE_METRIQUES_ADRESSE, désactivée par défaut), pour le nœud comme pour la boîte. Seulement des agrégats sur tout le serveur : par modèle de route (jamais le chemin réel) et classe de statut, jamais par boîte, adresse IP ou endpoint. Écrit à la main, sans dépendance nouvelle.

## Alternatives écartées

- Relais pur, sans stockage : casse le hors-ligne d'abord, la livraison différée et l'arrivée d'un membre en mode autonome ; exige une connexion permanente, que Doze suspend et que la revue du Play Store doit accepter (service de premier plan `remoteMessaging`). Sur un hébergement gratuit, c'est le nombre de requêtes qui limite, pas le stockage.
- Suppression à la livraison : la boîte devrait connaître les destinataires et ce que chacun a lu, une métadonnée de plus chez l'opérateur.
- Expiration des événements : demande des points de contrôle signés (docs/backlog/synchro-partielle.md).
- Métriques par boîte : elles révéleraient à l'opérateur l'activité et les horaires d'une entreprise.
- Ne plus déposer les photos dans la boîte quand le téléphone connaît un nœud : envisagé dans l'analyse, écarté pour la raison ci-dessus. La durée de vie suffit à borner le volume.
- Crates `metrics-exporter-prometheus` ou `axum-prometheus` : plus complètes, mais des dépendances pour une centaine de lignes.

## Conséquences

- En mode autonome, une photo de plus de N jours que plus aucun téléphone joignable n'a est perdue pour un nouvel arrivant ; l'appli affiche « Photo en attente ».
- Le quota par boîte et le plafond global portent surtout sur les N derniers jours de photos. SQLite réutilise les pages libérées sans réduire le fichier sur le disque.
- L'appli qui précède cette décision prend un 410 pour une erreur de synchro : déployer la boîte et l'APK ensemble.
- Les noms des fichiers expirés (64 caractères) restent dans la base.
