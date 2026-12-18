# DCS - Decentralized Communication System
[AGPL3.0]
## Présentation

DCS est une couche de transport pair à pair, chiffrée de bout en bout, adressée par identité. Les extrémités sont des comptes auto-certifiants ; l'application  ne dépend d'aucun serveur. La livraison est asynchrone ; cela permet à un destinataire dont tous les appareils sont hors ligne de recevoir le paquet à son retour en ligne.


## Réseau

Kademlia réduit à `FIND_NODE` est utilisé comme base.

Le stockage est porté par des **boules**, définies par la distance cyclique modulo 2^m. Les boules sont concentriques autour de l'adresse.
```math
d(x,y) = \min\big(|x-y|,\; 2^m-|x-y|\big), \qquad B(c, r) = \{\, x : d(x,c) \le r \,\}
```

Le rayon ε est ajusté pour qu'une boule contienne environ β nœuds, à partir d'une estimation locale de la taille du réseau, sans coordination :

```math
\hat n = \frac{\sum_i (c_i - 1)}{\sum_i 2\,d_i / 2^m}
```

c_i est le nombre de nœuds trouvés autour de la cible i, et d_i la distance du plus lointain. Les cibles sont l'identifiant propre du nœud et des points tirés uniformément

Deux nœuds estiment des rayons différents, mais leurs boules sont emboîtées.

**Durcissement des tables de routage :**
- l'adresse réseau est vérifiée par un nonce signé, ce qui interdit l'amplification ;
- le privilège d'ancienneté est plafonné, et le remplaçant est tiré au hasard dans le cache ;
- les lookups empruntent q chemins disjoints, comme dans S/Kademlia.


On ajoute également un cache des noeuds contacter par des applications pour pouvoir leurs envoyer des paquets rapidement (exemples : lors d'échange de message)

## Identité

L'adresse est le résultat d'une preuve de travail.

```math
w = \mathrm{Argon2id}(P_0 \,\|\, H(R_1)), \qquad \mathrm{id} = H(w), \qquad \text{valide si } H'(w) < 2^{m-z}
```



**Clés :**
- le secret du compte, présent sur le seul appareil maître, détermine la clé de compte P. P ne signe que la liste des appareils, laquelle expire pour borner le rejeu d'une liste révoquée ;
- chaque appareil tire une clé d'appareil, qui signe son adresse réseau, ses relèves, ses accusés, ses pré-clés et ses réponses de nœud, et une clé d'identité Signal. Leur inscription dans la liste tient lieu de certificat ;
- R₁ est conservée hors ligne sous forme de phrase.

```mermaid
flowchart TD
  R["R₁ : phrase hors ligne"]
  s["secret du compte (maître seul)"]
  P["P : clé de compte"]
  L["liste des appareils<br/>signée par P, expirante"]
  D1["appareil 1 : clé d'appareil, clé d'identité"]
  D2["appareil 2 : clé d'appareil, clé d'identité"]
  s --> P
  R -.->|"rotation"| P
  P -->|"signe"| L
  L --> D1
  L --> D2
```

Le journal est une chaîne d'engagements par hachage ; l'entrée i, (Rᵢ, Pᵢ, H(Rᵢ₊₁)), est signée par Rᵢ. Une rotation révèle Rᵢ et invalide l'ancien maître ; l'adresse et la preuve de travail sont conservées. Elle est annoncée sur tous les canaux ouverts, et les correspondants épinglent le journal. La boule conserve sans limite la preuve d'identité et le plus long journal vu, pour permettre la récupération du compte depuis un appareil jamais connecté.

```mermaid
flowchart LR
  id["adresse"] -.-|"preuve de travail"| E0
  E0["P₀, H(R₁)"] -->|"engagement"| E1["R₁, P₁, H(R₂)<br/>signée par R₁"]
  E1 -->|"engagement"| E2["R₂, P₂, H(R₃)<br/>signée par R₂"]
```


## Boîtes aux lettres

Les gardiens sont le serveur du compte s'il répond (et existe), sinon la boule. La boule conserve les paquets jusqu'au TTL.

L'accés est controlé et repose sur une clé de boîte partagée entre les comptes autorisés. On signe chaque paquet avec son empreinte et le compte visé. Pour révoquer l'accès d'un compte il faut changer la clé d'accès (par un journal de rotation).

Un expéditeur sans clé de boîte paie une preuve de travail liée au paquet, au compte et à la date. Son dépôt va dans une file de capacité bornée et non prioritaire.

Lorsque l'espace alloué est plein, le gardien évince le plus vieux paquet de la plus grosse boîte.

Pour relveé une requete est envoyer au gardien par l'appareil . Elle est signée de manière à être non rejouable. Tous les gardiens publient d'abord leurs empreintes, puis l'appareil relève les paquets. On n'efface la boîte qu'après avoir reçu un accusé de réception signé.

```mermaid
sequenceDiagram
  participant A as Émetteur
  participant G as Gardiens (serveur, sinon boule)
  participant B as Destinataire
  A->>B: copie (directe ou tunnel)
  Note over A: pas d'accusé
  A->>G: dépôt signé par la clé de boîte
  B->>G: relève signée (nonce, date, gardien)
  G-->>B: empreintes, puis paquets manquants
  B->>G: accusé signé
  Note over G: efface
```


## Tunnels

Le routage est en oignon. ℓ relais, cellules de taille fixe L.

Les relais sont tirés dans une réserve alimentée par les lookups aléatoires de l'estimation de n.

On crée un circuit pour répondre aux besoins du nœud (lookup pour trouver un destinataire, communication de pré-clés, etc... ; tout ce qui est induit par des communications de l'application) et un par canal.


```mermaid
sequenceDiagram
  participant A as Expéditeur
  participant R1 as Relais 1
  participant R2 as Relais 2
  participant R3 as Sortie
  participant B as Destinataire
  A->>R1: E_R1(E_R2(E_R3(copie scellée)))
  R1->>R2: E_R2(E_R3(copie scellée))
  R2->>R3: E_R3(copie scellée)
  R3->>B: copie scellée
```

## Chiffrement de bout en bout

Un profil de sécurité est décidé à l'ouverture d'un canal de communication.

| Profil | Construction | Copies par envoi |
| --- | --- | --- |
| `raw` | aucune ; seuls le lien et le tunnel | une par appareil |
| `asym` | libsignal : PQXDH (X25519 + ML-KEM-1024), Double Ratchet + SPQR, Sesame, Sealed Sender (v1) | a + a′ − 1 |
| `asym-groupe` | fan-out par paires sur `asym` | p × a, p ≤ p_max |

Pour les groupes, la liste des membres est une chaîne authentifiée dont l'autorité provient du créateur.

Le réseau assume en fait les fonctions du serveur de Signal :
- l'annuaire est remplacé par la liste signée ;
- le stock de pré-clés est confié aux gardiens (avec un lot distinct par gardien);
- la file par appareil devient la boîte du compte ;
- le certificat d'expéditeur est remplacé par la preuve d'identité, le journal et la liste.


```mermaid
sequenceDiagram
  participant A as Émetteur
  participant G as Gardiens
  participant B as Destinataire
  B->>G: pré-clés signées (lot distinct par gardien)
  A->>G: demande (tunnel + preuve de travail)
  G-->>A: bundle, pré-clé à usage unique retirée
  Note over A: vérifie journal, liste, signatures<br/>puis PQXDH
  A->>B: première copie scellée (remise ou dépôt)
  Note over A,B: Double Ratchet + SPQR
```


Un paquet porte trois niveaux de chiffrement emboîtés :

```text
┌─ Lien Noise ──────────────────────────────────────────────────────┐
│ ┌─ Relais 1 ────────────────────────────────────────────────────┐ │
│ │ ┌─ Relais 2 ────────────────────────────────────────────────┐ │ │
│ │ │ ┌─ Relais 3 ────────────────────────────────────────────┐ │ │ │
│ │ │ │ ┌─ Sealed Sender ───────────────────────────────────┐ │ │ │ │
│ │ │ │ │ ┌─ Double Ratchet + SPQR ───────────────────────┐ │ │ │ │ │
│ │ │ │ │ │ charge utile                                  │ │ │ │ │ │
│ │ │ │ │ └───────────────────────────────────────────────┘ │ │ │ │ │
│ │ │ │ └───────────────────────────────────────────────────┘ │ │ │ │
│ │ │ └───────────────────────────────────────────────────────┘ │ │ │
│ │ └───────────────────────────────────────────────────────────┘ │ │
│ └───────────────────────────────────────────────────────────────┘ │
└───────────────────────────────────────────────────────────────────┘
          L fixe à chaque saut ; ℓ = 0 retire les couches de relais
```

## Transport

Les liens sont chiffrés par Noise en échange hybride X25519 + ML-KEM-768, et authentifiés par la clé d'appareil et la fiche. Un nœud surchargé répond d'abord par un cookie sans état : un MAC de l'adresse source sous un secret renouvelé périodiquement. Le nombre de poignées de main est plafonné.



## Architecture

Le cœur est un démon par appareil. Il assure le fonctionnement de DCS. Les applications sont des processus distincts. Elles partagent donc le compte et le nœud. Elles sont isolées par un identifiant d'application scellé dans chaque copie.

