# Synchro partielle des événements d'un chantier clôturé

Demande (12 déc.) : à la première connexion d'un nouvel inscrit, ne pas télécharger tout l'historique de l'entreprise ; un chantier clôturé ne se charge qu'à l'affichage.

Fait (ADR 0011) : pour les photos.

Fait (ADR 0012) : pour les messages, par maillons. Reste éventuellement : la voie de la boîte, qui ne peut pas trier sans révéler le chantier.

Analyse d'origine, pour les événements : les chaînes sont par auteur et traversent les chantiers (seq, prec), donc un journal partiel ne se vérifie plus de bout en bout ; les heures et les rôles ont besoin de tous les pointages et de tous les `membre.role`. Piste : ne différer que les `message.*` des chantiers clos, avec une vérification par « points de contrôle » signés. Demande un ADR et une évolution du format (v).
