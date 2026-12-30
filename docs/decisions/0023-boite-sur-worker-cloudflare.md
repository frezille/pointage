# ADR 0023 : la boîte aux lettres sur un Worker Cloudflare

Date : 2026-12-30. Statut : proposé (prototype testé en local, rien de déployé).

## Contexte

La boîte (ADR 0006, 0015) est un service à héberger : une VM, un tunnel, des mises à jour, de la surveillance. L'utilisateur ne veut pas maintenir un service complet, et une PME sans informaticien ne le fera pas non plus. Une étude du 2026-12-30 a écarté, pour un premier pas, les dossiers Google Drive et OneDrive (droits d'accès des API : `drive.file` ne voit pas les fichiers des collègues, `drive` est restreint, OneDrive exige une vérification d'éditeur). Nextcloud/WebDAV reste possible. Restait une boîte « créée puis oubliée » sur un hébergement sans serveur, avec l'offre gratuite de Cloudflare.

## Décision

1. Un Worker Cloudflare en Rust (crate `worker` 0.10, encore en bêta côté Cloudflare), dossier `boite-worker/`, hors de l'espace de travail Cargo (cible wasm32). Même protocole HTTP que la boîte Docker (docs/boite.md), mêmes enveloppes, mêmes jetons, mêmes codes d'erreur.
2. Un Durable Object SQLite par boîte (nommé par l'identifiant de boîte) : jeton, enveloppes en ajout seul (triggers contre UPDATE et DELETE), fichiers à durée de vie, noms des fichiers expirés, quota par boîte. Un objet « annuaire » compte les boîtes (POINTAGE_BOITE_MAX), sollicité seulement au premier dépôt d'une boîte. Une boîte inconnue n'écrit rien : lire un identifiant au hasard ne crée pas d'objet stocké.
3. Plus d'attente longue ni de réveils. `GET /boite/{id}/attendre` répond tout de suite avec le dernier rang. Chaque réponse porte `x-pointage-delai` (secondes) : le téléphone revient après ce délai. Par défaut 30 s au premier plan et 15 min en arrière-plan (WorkManager) ; le serveur monte à 60, 180 puis 900 s quand la boîte consomme 50 %, 80 %, 100 % de son budget de requêtes du jour (POINTAGE_REQUETES_JOUR, 5 000 par défaut, remis à zéro à minuit UTC). Au-delà du budget, les lectures sont refusées en 429 ; les dépôts passent toujours.
4. Purge des fichiers par alarme du Durable Object, programmée à la date d'expiration du plus ancien (aucun réveil horaire pour rien).
5. La boîte Docker reste l'implémentation pour qui s'héberge lui-même et garde l'attente longue et UnifiedPush.

## Alternatives écartées

- Attente longue conservée : un objet gardé actif 24 h consomme environ 10 800 Go-s par jour (hypothèse de 128 Mo, NON VÉRIFIÉ) sur 13 000 gratuits : une seule équipe. Elle exige aussi un service de premier plan côté téléphone.
- WebSocket avec hibernation : la durée n'est pas facturée au repos et 100 messages entrants comptent pour 5 requêtes (source : page de tarifs des Durable Objects), mais il faut une connexion permanente, donc le service de premier plan que la revue Play peut refuser. Piste pour le seul premier plan, après mesure ; non prototypée.
- Dossier Nextcloud/WebDAV : sans validation ni coût, mais l'entreprise doit avoir (ou installer) un Nextcloud. Gardé comme repli (étude du 2026-12-30).
- Base hébergée type Supabase : c'est la même boîte déplacée, avec pause du projet gratuit après une semaine d'inactivité.
- Crate `worker` contre une réécriture en TypeScript : TypeScript est plus courant sur Workers mais hors de la règle « tout en Rust ». Le prototype montre que la crate suffit (SQL, alarmes, Durable Objects).

## Conséquences

- Dépendance à Cloudflare, qui voit les adresses IP, les identifiants de boîte, les tailles et les horaires, jamais le contenu (chiffré, ADR 0006). À écrire dans la politique de confidentialité (docs/confidentialite.md, branche de publication) si ce choix est retenu.
- L'appli doit changer (docs/backlog/boite-worker-client.md) : respecter `x-pointage-delai`, ne plus compter sur l'attente longue, accepter le 429, ne plus demander `/boite/vapid`. Sans ce changement, une ancienne appli rappellerait `attendre` en boucle : ne pas la pointer sur un Worker.
- Les métriques Prometheus (ADR 0015) ne sont pas portées : le tableau de bord Cloudflare les remplace. `x-pointage-mesure` (lignes lues et écrites) s'active avec POINTAGE_MESURES=1 pour mesurer.
- Pas de facture surprise sur l'offre gratuite, mais au dépassement d'une limite la synchro s'arrête jusqu'à minuit UTC ; les pointages restent sur les téléphones. Limites vérifiées le 2026-12-30 : 100 000 requêtes, 13 000 Go-s, 100 000 lignes écrites, 5 millions lues par jour, 5 Go de stockage ; 8 Mo par ligne ; 10 ms de calcul par requête HTTP (Worker, offre gratuite).
- Piège de la crate : `set_alarm` avec un entier prend un délai en millisecondes, pas une date.

## Mesures du prototype (workerd local, 2026-12-30)

Lignes lues et écrites par requête (compteurs du curseur SQL) : dépôt d'enveloppe 5 lues, 3 écrites (4 au premier, avec le schéma) ; lecture de 2 enveloppes 5 lues ; lecture vide ou `attendre` 2 lues, 0 écrite ; fichier de 236 Ko : dépôt 4 lues, 6 écrites, relecture 2 lues, redépôt 1 écrite. Module Wasm : 556 Ko, 176 Ko compressé. Une équipe de 5 techniciens consomme de l'ordre de 1 700 requêtes et 1 000 lignes écrites par jour (hypothèse : 2 h d'appli ouverte, 40 événements et 10 photos par technicien), soit environ 2 % des 100 000 gratuits. Le temps de calcul réel par requête (limite de 10 ms) n'est pas mesurable en local, où l'horloge ne bouge pas pendant le calcul : NON VÉRIFIÉ, à relever sur le compte de l'utilisateur (`wrangler tail`, tableau de bord).
