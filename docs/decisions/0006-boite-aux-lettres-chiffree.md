# ADR 0006 : synchroniser sans nœud, par une boîte aux lettres chiffrée

Date : 2026-12-11. Statut : accepté.

## Contexte

Une entreprise peut créer son journal sur un téléphone, sans nœud (mode autonome). Ses appareils doivent pourtant se synchroniser de façon fiable, même s'ils ne sont jamais en ligne au même moment. Le pair à pair direct (Iroh, ADR 0004) ne règle pas ce problème de présence : sans pair toujours allumé, deux téléphones ne s'échangent rien tant qu'ils ne sont pas joignables ensemble. Signal le résout par un serveur qui garde les messages chiffrés jusqu'à leur remise, sans pouvoir les lire.

## Décision

- Un serveur « boîte aux lettres » stocke et relaie des enveloppes chiffrées, sans rien en comprendre. Il peut être public, mutualisé ou auto-hébergé ; il n'est pas un pair et ne vérifie aucune règle d'admission.
- Chaque événement signé (format inchangé, ADR 0002) est chiffré avant de sortir du téléphone, avec une clé symétrique de l'entreprise (AEAD). La boîte ne voit qu'un identifiant de boîte, une taille et une date.
- La clé de l'entreprise n'existe que sur les appareils. Elle est transmise dans l'invitation, à côté du code, jamais au serveur.
- Au départ d'un membre, un responsable émet une nouvelle clé (époque suivante), envoyée chiffrée pour chaque membre restant. Les anciennes époques restent lisibles par les membres actuels, pour l'historique.
- L'identifiant de boîte est dérivé de la clé de l'entreprise : sans la clé, on ne peut ni lire ni lister la boîte. Le dépôt et la lecture exigent un jeton dérivé de la clé (la boîte n'en garde que le SHA-256). La boîte ne peut pas vérifier les signatures sans lire le contenu : ce sont les téléphones qui les vérifient à la réception, par l'admission habituelle.
- Le nœud d'entreprise reste possible et prioritaire : il joue le rôle de boîte aux lettres en clair, chez l'entreprise. Iroh reste une piste pour la synchro directe sur un chantier sans réseau.

- Enveloppe : XChaCha20-Poly1305, clair = JSON {charge, sig}, données associées = identifiant de boîte. Binaire : `version(1)=1 | époque(4, grand-boutiste) | nonce(24) | chiffré`. Détail et routes : docs/boite.md.

## Alternatives écartées

- Double ratchet de Signal (confidentialité persistante par message) : conçu pour des conversations, lourd pour un journal partagé que chaque nouveau membre doit pouvoir relire. La rotation de clé au départ d'un membre suffit au besoin.
- MLS (RFC 9420) : adapté aux groupes, mais une dépendance lourde pour 5 personnes. À réévaluer si les équipes grandissent.
- DHT Mainline et relais publics d'Iroh seuls : pas de stockage, donc pas de remise différée ; les IP des membres sont publiées.
- Boîte aux lettres en clair : un tiers lirait les heures et les messages de l'entreprise.

## Conséquences

- Nouveau format d'enveloppe chiffrée (pas de changement du format des événements), nouveau type d'événement pour la rotation de clé, nouvelle API de boîte aux lettres.
- La perte de tous les appareils sans nœud ni sauvegarde de la clé rend le journal illisible : prévoir une sauvegarde de la clé (QR imprimé ou fichier chiffré par mot de passe).
- Les métadonnées (adresse IP, volume, horaires de dépôt) restent visibles de l'opérateur de la boîte.
- Primitive retenue : XChaCha20-Poly1305 (nonce aléatoire de 24 octets sans risque de collision), crate `chacha20poly1305` 0.11 (RustCrypto), ajoutée avec l'accord de l'utilisateur. Alternative écartée : AES-GCM (nonce de 12 octets, plus fragile avec un nonce aléatoire).
