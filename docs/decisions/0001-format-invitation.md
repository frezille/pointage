# ADR 0001 : format des invitations (v1)

Date : 2026-12-10. Statut : accepté.

## Contexte

Une invitation sert aujourd'hui à rejoindre le nœud d'entreprise par HTTP. La cible est une appli Android qui fonctionne soit en pair à pair entre téléphones, soit avec un nœud d'entreprise, qui sera un pair optionnel. Le format ne doit pas supposer que le nœud HTTP est le seul point d'entrée.

## Décision

Une invitation est un lien dont le fragment (après `#`, jamais envoyé au serveur) porte :

    rejoindre=<code>   code à usage unique (XXXX-XXXX-XXXX)
    e=<id>             identifiant de l'entreprise : hash de son premier événement « entreprise »
    n=<clé>            clé publique du pair qui a émis l'invitation (aujourd'hui le nœud)
    v=1                version du format

La partie avant le fragment (`https://hôte`) n'est qu'une adresse pour joindre ce pair. Le QR contient le lien complet. L'appli refuse une invitation dont `e` ne correspond pas à l'entreprise du nœud joint.

En mode pair à pair, le même fragment pourra être porté par un autre schéma (par exemple `pointage:`), avec une ou plusieurs adresses de pairs en option, sans changer les champs existants.

## Alternative écartée

Un code nu, rattaché implicitement au nœud qui l'a émis : simple, mais il n'identifie ni l'entreprise ni le pair. Il est toujours accepté à la saisie, pour l'usage à la main.

## Conséquences

- L'identifiant d'entreprise ne dépend ni du nœud, ni de son adresse, ni d'un nom.
- Le code reste vérifié par le pair qui l'a émis ; en pair à pair, il faudra une invitation signée par un responsable (à définir).
