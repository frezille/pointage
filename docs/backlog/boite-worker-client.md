# Appli : changements pour la boîte sur Worker (ADR 0023)

À faire dans le cœur Rust (synchro, ADR 0017), après la fusion de la PR 1 et la validation de l'ADR 0023.

- Lire `x-pointage-delai` de chaque réponse de la boîte et attendre ce nombre de secondes avant la synchro suivante (premier plan) ; garder le minimum de 15 minutes en arrière-plan.
- Remplacer l'attente longue (`attendre_boite`) par un simple relevé du dernier rang quand la boîte est un Worker ; rien ne la distingue de la boîte Docker côté protocole, donc la réponse sans attente et le délai suffisent : une réponse immédiate dont le rang n'a pas changé n'est plus rappelée avant le délai.
- Traiter 429 comme « revenir plus tard » (délai donné), pas comme une erreur de synchro.
- Ne plus appeler `/boite/vapid` ni `/abonnements` : le Worker ne les sert pas (réponse 400), l'appli doit tomber sur la synchro périodique sans erreur.
- Écran de réglage de la boîte : maquette HTML d'abord (règle d'interface), seulement si un choix visible est nécessaire.
- Boîte vidée ou remplacée : les enveloppes marquées déposées ne repartent pas. Prévoir un « tout redéposer » (liste `deposes` remise à zéro), idempotent côté boîte pour les fichiers ; pour les enveloppes, ajouter un contrôle de doublon (le nom ou l'empreinte) avant d'y recourir.
