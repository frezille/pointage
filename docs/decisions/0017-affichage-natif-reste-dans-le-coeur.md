# ADR 0017 : affichage natif, tout le reste dans le cœur Rust

Date : 2026-12-13. Statut : accepté (décision de l'utilisateur). Complète l'ADR 0004, dont l'hypothèse « Android seul » ne tient plus.

## Contexte

Une version iOS viendra. Le cœur Rust (`pointage-core`) porte déjà le journal, les signatures, l'admission, le chiffrement de la boîte et le calcul des heures. Mais l'appli Android garde environ 1 600 lignes hors écrans, dont une bonne part n'a rien de propre à Android : l'orchestration de la synchro avec le nœud et la boîte, les appels HTTP, la lecture des liens d'invitation et des QR, l'état dérivé du journal (chantiers, fil, invitations en cours). Écrire iOS sans rien changer reviendrait à réécrire cette logique en Swift, avec deux comportements qui divergent.

## Décision

1. L'affichage est natif de chaque système : Jetpack Compose sur Android, SwiftUI sur iOS. Les maquettes HTML restent la référence commune des écrans.
2. Tout le reste passe dans le cœur Rust, exposé par UniFFI (Kotlin aujourd'hui, Swift demain) : journal, synchro, réglages de synchro (adresses, rangs de lecture), décisions réseau, lecture des liens et des QR, état dérivé du journal.
3. Le code natif ne garde que ce que seul le système fournit : notifications, tâches de fond (WorkManager, BGTaskScheduler), caméra et photos, stockage des préférences d'affichage, et le transport HTTP.
4. Transport : le cœur construit chaque requête (méthode, URL, en-têtes, corps, délai) et interprète la réponse (codes, redirections, JSON). Le système ne fait que porter la requête, par une interface `Transport` qu'il implémente en quelques lignes (HttpURLConnection sur Android, URLSession sur iOS). Ainsi l'appli suit le magasin de certificats du téléphone, son proxy et son VPN, sans dépendance réseau dans le cœur.

Ordre : 1. synchro, réseau, liens et QR (ce lot) ; 2. état dérivé du journal (chantiers, fil, invitations en cours, non lus, choix des notifications, création des invitations) ; 3. appli iOS.

## Alternatives écartées

- Compose Multiplatform pour partager l'interface : UniFFI ne génère officiellement que du Kotlin pour la JVM ; sur iOS il faudrait des générateurs tiers en version 0.x (Gobley, Ubique), au cœur de l'appli.
- Client HTTP dans le cœur (`ureq` avec rustls, déjà utilisé par le nœud) : une dépendance de plus dans l'appli, et des certificats tirés de webpki-roots au lieu du magasin du téléphone (une CA d'entreprise ou un certificat ajouté par l'utilisateur serait refusé). Le vérificateur de plateforme de rustls demande une initialisation propre à Android : plus de code natif, pas moins.
- Tout réécrire en Swift le moment venu : deux implémentations de la synchro à garder identiques.

## Conséquences

- Les réglages de synchro quittent les SharedPreferences pour une table `reglages` de la base de l'appareil (hors du journal : une valeur s'y remplace). Les valeurs existantes sont reprises une fois au premier lancement.
- Contrainte iOS connue, hors de ce lot : pas d'attente longue en arrière-plan, le réveil passe par APNs ; la boîte envoie du Web Push VAPID, il faudra un relais Web Push vers APNs. À trancher dans un ADR dédié.
