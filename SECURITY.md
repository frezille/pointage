# Sécurité

## Signaler une vulnérabilité

Merci de ne pas ouvrir d'issue publique. Utilisez le signalement privé de GitHub
(onglet « Security » du dépôt, « Report a vulnerability »). Décrivez la version, la
configuration et les étapes pour reproduire.

## Déploiement

- Le nœud sert du HTTP sur 127.0.0.1. Toute instance joignable depuis les téléphones doit
  être placée derrière un proxy ou un tunnel HTTPS : la PWA l'exige de toute façon.
- `noeud.cle` est la clé privée du nœud : elle ne quitte le serveur que dans une
  sauvegarde chiffrée.
- Les codes d'invitation sont à usage unique et expirent (72 h par défaut). Ne les
  partagez que par un canal privé.
