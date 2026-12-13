# ADR 0014 : rotation de la clé de la boîte aux lettres

Date : 2026-12-12. Statut : accepté (2026-12-13). Précise l'ADR 0006, qui prévoyait la rotation sans la détailler.

## Contexte

La clé de l'entreprise (ADR 0006) chiffre tout ce qui passe par la boîte aux lettres. Elle voyage dans le lien d'invitation et ne change jamais. Un membre exclu (ADR 0013), un téléphone volé ou un lien d'invitation qui fuit (SMS, capture d'écran) donnent donc la lecture de la boîte pour toujours, même si l'invitation est annulée. Constat de l'audit de sécurité du 2026-12-12.

## Décision

1. Époques. La clé d'époque 0 est celle d'aujourd'hui. Une rotation crée la clé d'époque n+1 : 32 octets aléatoires, tirés par le téléphone d'un responsable. Les enveloppes portent déjà leur époque.
2. Remise aux membres. Nouveau type connu `boite.cle`, signé par un responsable, corps : `epoque`, `cles` (pour chaque membre restant, hors nœud et hors exclus : la nouvelle clé chiffrée pour lui), `apercu` (« Clé de l'équipe changée »). Chiffrement pour un membre : X25519 entre une clé éphémère et la clé Ed25519 du membre convertie en Montgomery (`to_montgomery`, `to_scalar_bytes` d'ed25519-dalek, sans nouvelle dépendance), dérivation SHA-256 avec un contexte « pointage-cle-v1 », puis XChaCha20-Poly1305. Le nœud et la boîte ne voient que du chiffré.
3. Quand tourner, toujours automatiquement, par le téléphone du responsable concerné :
   - après chaque exclusion (ADR 0013), par celui qui exclut ;
   - quand une de ses invitations ne vaut plus : annulée (ADR 0008), expirée ou utilisée. Son lien portait la clé courante ; et un nouveau venu entré par un lien d'avant une rotation reçoit ainsi la clé courante.
   Pas de bouton « Changer la clé » (décidé sur la maquette, 2026-12-13) : il ne couvrirait aucun cas de plus.
4. Historique. Chaque rotation dépose aussi dans la boîte une enveloppe « trousseau » : la clé d'époque n chiffrée par la clé d'époque n+1. Qui a la clé courante remonte toutes les époques et relit l'historique, comme le veut l'ADR 0006 ; un exclu, qui n'a pas la nouvelle clé, ne lit rien de ce qui suit.
5. Adresse de la boîte. L'identifiant, le jeton et le nom des fichiers restent dérivés de la clé d'époque 0 : une seule boîte par entreprise, et le serveur ne voit pas les rotations. Après une rotation, le lien d'invitation porte la clé courante (`k`), son époque (`n`) et la clé d'époque 0 (`k0`).
6. Scellement. Un événement est scellé avec la clé de la dernière rotation qui le précède dans le journal de l'appareil qui dépose ; `boite.cle` part donc avec la clé d'avant, et un membre qui lit la boîte dans l'ordre reçoit la rotation avant d'en avoir besoin. Une enveloppe qu'aucune clé connue n'ouvre est gardée (table `illisibles`) et rouverte dès qu'une clé arrive.
7. Rotations concurrentes. Deux responsables qui tournent en même temps créent deux clés pour la même époque. Les deux sont gardées : on ouvre avec l'une ou l'autre, on scelle avec celle dont l'événement `boite.cle` a le plus petit hash.
8. Écrans : aucun. La rotation ne se voit pas, sinon par l'aperçu « Clé de l'équipe changée » pour un client qui ne connaît pas le type.

## Alternatives écartées

- Une nouvelle boîte par époque : il faudrait recopier l'historique ou donner toutes les anciennes adresses aux nouveaux venus ; l'adresse fixe est plus simple et le serveur n'apprend rien de plus.
- Clé distincte pour le chiffrement (X25519 publiée dans l'adhésion) : plus propre en théorie, mais change l'adhésion et laisse sans solution les membres déjà inscrits. La conversion Ed25519 vers X25519 est étudiée et jugée sûre pour cet usage (eprint 2021/509, cité par ed25519-dalek).
- MLS (RFC 9420) : déjà écarté par l'ADR 0006, trop lourd pour 5 personnes.
- Ne plus mettre la clé dans le lien, et la remettre chiffrée après l'adhésion : supprime la fuite par le lien, mais un nouveau venu sans nœud ne pourrait rien recevoir avant qu'un responsable soit en ligne. Gardé au backlog, à reprendre avec la synchro pair à pair.

## Conséquences

- Un exclu connaît toujours l'adresse et le jeton de la boîte : il peut y lire du chiffré et y déposer des enveloppes que les téléphones refusent (elles ne s'ouvrent pas). C'est du bruit, pas une fuite ; le quota par boîte le limite.
- Un lien d'invitation qui fuit reste lisible jusqu'à la rotation suivante, au plus jusqu'à l'expiration de l'invitation.
- Un événement écrit hors ligne par un membre qui n'a pas encore reçu la rotation part scellé avec l'ancienne clé : l'exclu peut le lire. Il a été écrit avant que son auteur connaisse le retrait.
- Le nom d'un fichier dans la boîte dérive de la clé d'époque 0 : un exclu peut relier un nom à l'empreinte d'une photo qu'il connaît déjà, pas lire une photo nouvelle.
- Le nœud n'utilise pas la boîte : rien ne change pour lui, sinon l'archivage de `boite.cle`.
- Les téléphones se mettent à jour ensemble : un ancien téléphone ne sait pas ouvrir une époque > 0 et compte ces enveloppes comme illisibles jusqu'à sa mise à jour.
