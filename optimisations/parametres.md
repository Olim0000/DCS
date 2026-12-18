# Paramètres à optimiser

Tous les paramètres réglables de DCS, avec leur valeur actuelle et l'endroit où elle est fixée. Source : spécification IV.9 et le code de [coeur/](../coeur/).

**Définit le réseau** : deux valeurs différentes donnent deux réseaux incompatibles. Ces paramètres se fixent une fois pour toutes ; les autres peuvent varier d'un nœud à l'autre.

## Dans le code (cœur, phase 1)

| Symbole | Rôle | Valeur | Où | Définit le réseau |
| --- | --- | --- | --- | --- |
| k | Taille d'un bucket, nœuds rendus par FIND_NODE | 20 | `Params` ([params.rs](../coeur/src/params.rs)) | oui |
| α | Requêtes en vol par lookup | 3 | `Params` | non |
| β | Nœuds visés dans une boule | 20 | `Params` | oui |
| — | Délai d'une requête | 1 s | `Params` | non |
| T | Cibles de l'estimation de n | 8 | en dur, [dcsd.rs](../coeur/src/bin/dcsd.rs) | non |
| — | Période de réestimation de n | 10 min | `ESTIMATE_EVERY`, dcsd.rs | non |
| — | Période de rafraîchissement des buckets | 1 h | `REFRESH_EVERY`, dcsd.rs | non |
| — | Taille max d'un datagramme | 1 400 o | `MAX_DATAGRAM` ([message.rs](../coeur/src/message.rs)) | oui |
| — | Contacts max par réponse | 255 | `MAX_NODES`, message.rs | oui |

## Dans la spécification seulement (pas encore codés)

| Symbole | Rôle | Valeur | Définit le réseau |
| --- | --- | --- | --- |
| m | Taille d'un identifiant | 256 bits | oui |
| q | Chemins disjoints par lookup | 4 ; 8 si > 10 % de nœuds hostiles | non |
| ℓ | Relais par tunnel | 3 ; 0 sur demande | non (par canal) |
| L | Taille d'un paquet | 2 Ko | non |
| W | Mémoire Argon2id | 64 Mo | oui |
| z | Difficulté de la preuve de travail | 7 | oui |
| TTL | Conservation chez un gardien | 7 jours | non |
| T_tun | Durée de vie d'un tunnel | ≈ 10 min | non |
| T_liste | Expiration de la liste des appareils | ≈ 7 jours | non |
| T_anc | Plafond d'ancienneté en table | ≈ 7 jours | non |
| — | Taille du cache de remplacement, par bucket | non fixée (IV.3 le suppose) | non |
| Q_p, Q_d | Paquets et dépôts par heure et par appareil | ≈ 1 000 et ≈ 500 | non |
| a_max | Appareils comptés dans les quotas | 4 | non |
| Q_n | Plafond global des boîtes d'un nœud | ≈ 64 Mo | non |
| Q_i | Dépôts d'inconnu par boîte | quelques dizaines | non |
| T_grâce | Grâce de l'ancienne clé de boîte | 24 h ; 0 après rotation | non |
| T_pk | Renouvellement des pré-clés durables | ≈ 1 semaine | non |
| u | Pré-clés à usage unique par appareil et par gardien | ≈ 16 de chaque sorte | non |
| p_max | Membres d'un groupe | 256 | non |

## Proposés (ni dans la spécification ni dans le code)

Cache des fiches déjà résolues, pour ne pas refaire un lookup RESOLVE (q chemins disjoints) à chaque paquet. La fiche est vérifiable sans confiance (III.1), on peut donc la réutiliser tant qu'elle n'a pas expiré.

| Symbole | Rôle | Valeur | Définit le réseau |
| --- | --- | --- | --- |
| C_f | Fiches gardées en cache | à fixer | non |
| T_f | Durée de validité d'une fiche en cache | à fixer, ≤ expiration de la fiche | non |

À trancher :

- refaire le lookup dès qu'un envoi direct échoue (appareil déplacé ou éteint) ?
- garder le cache en mémoire seulement, ou le chiffrer comme l'état des canaux (III.3) ? Il révèle les correspondants à qui saisit l'appareil.

## À noter

- L (2 Ko) dépasse `MAX_DATAGRAM` (1 400 o) : l'un des deux doit bouger avant les paquets de taille fixe.
- T, la période d'estimation et celle de rafraîchissement sont en dur dans `dcsd` et non dans `Params`, contrairement à la règle IV.9.
- Le cache de remplacement de IV.3 n'a ni taille dans la spécification ni implémentation : un bucket plein oublie le nouveau venu si le plus ancien répond.
