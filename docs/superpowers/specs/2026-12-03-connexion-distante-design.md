# Connexion à distance sans port ouvert ni VPN : conception

Date : 2026-12-03. Statut : à approuver.

## Intention

Reemote sert à allumer/éteindre un ordinateur distant et à en prendre le contrôle. Aujourd'hui le
client doit joindre l'hôte en TCP sur le port 7878 : ça ne marche qu'en réseau local, ou avec un
port ouvert / un VPN, deux choses que l'utilisateur refuse. Objectif : cliquer sur l'ordinateur
fixe dans la liste et se connecter, que l'on soit sur le même réseau ou non.

## Objectifs

- Connexion de bout en bout depuis n'importe quel réseau, sans ouvrir de port, sans VPN.
- Un clic après un appairage unique (plus d'adresse IP à saisir pour la connexion à distance).
- Le réseau local continue de fonctionner en direct, comme aujourd'hui.
- Conserver le protocole actuel (mot de passe Argon2id, ChaCha20-Poly1305) : un relais ou un
  serveur de rencontre ne doit jamais voir l'écran ni les frappes.

## Hors périmètre

- Allumer l'ordinateur depuis l'extérieur (Wake-on-LAN distant) : écarté pour l'instant, il
  demanderait un appareil toujours allumé sur place.
- Serveur de relais maison ou auto-hébergé : on utilise l'infrastructure de la bibliothèque.

## Contraintes

- Le code existant est synchrone (`std::net`, un thread par flux). La bibliothèque retenue est
  asynchrone (tokio) : l'asynchrone doit rester confiné dans un module.
- `mobile/core` réutilise `client`, `proto`, etc. via `#[path]` : tout doit aussi compiler pour
  Android et iOS (cible `staticlib`/`cdylib`).
- Pas de réseau pour cargo dans la session : tout est validé par la CI uniquement.
- L'hôte ne doit rien exposer à Internet (règle du projet) : il ne fait que des connexions sortantes.

## Approches étudiées

- **A. Bibliothèque iroh (retenue)** : connexion directe QUIC (traversée de NAT) avec relais de
  secours public, identité = clé publique, chiffrement de bout en bout. Peu de code à écrire ;
  dépendance lourde (tokio, QUIC), à valider sur mobile.
- **B. WebRTC (`webrtc-rs`)** : STUN public, mais relais de secours et échange d'adresses à
  héberger soi-même ; plus lourd.
- **C. Serveur de rencontre + relais maison** : contrôle total, mais le plus long, le plus risqué
  en sécurité, et un serveur à exploiter.

Choix de l'utilisateur : A. Repli prévu : C si iroh ne convient pas aux mobiles.

## Conception

Principe : **tunnel**. On ne touche pas au protocole existant, on change seulement le transport.

- **Hôte** : en plus du `TcpListener`, un point de terminaison iroh (clé secrète générée une fois
  et stockée dans `reglages.txt`). Pour chaque flux bidirectionnel entrant, l'hôte ouvre une
  connexion TCP vers `127.0.0.1:<port>` et recopie les octets dans les deux sens. Le code de
  `host.rs` (poignée de main, session unique, marqueur BUSY, PING/PONG) est inchangé.
- **Client** : pour une connexion distante, ouvrir un écouteur local éphémère
  (`127.0.0.1:0`), relier chaque connexion à un flux iroh vers l'hôte, puis appeler
  `client::connect` sur cette adresse locale. Le sondage de présence marche de la même façon.
- **Identifiant d'hôte** : l'identifiant public (clé publique iroh) s'affiche sur l'hôte sous
  forme de texte et de QR. Le client le mémorise avec l'ordinateur ; le mot de passe reste
  demandé et vérifié par l'hôte comme aujourd'hui.
- **Choix du chemin** : le client tente d'abord l'adresse locale connue (court délai), puis
  l'identifiant distant. L'interface n'affiche qu'un seul ordinateur.
- **Module** : `src/tunnel.rs` (nouveau), seul endroit où vit tokio, exposé en fonctions
  synchrones (`start_host_tunnel`, `open_client_tunnel`).

## Sécurité

- Le trafic à travers iroh est chiffré par iroh, et le protocole Reemote ajoute son propre
  chiffrement par-dessus : le relais ne voit que du chiffré.
- Le mot de passe reste obligatoire. Limite d'essais de mot de passe à ajouter côté hôte, car
  l'hôte devient joignable depuis Internet par quiconque connaît l'identifiant.
- L'identifiant d'hôte n'est pas secret, mais ne doit pas être publié ; à dire dans l'interface.

## Risques et points ouverts

- Compatibilité d'iroh avec Android/iOS et poids du binaire : à confirmer en premier (spike).
- Dépendance à l'infrastructure de relais publique : disponibilité non garantie.
- Latence en mode relais (si la connexion directe échoue, notamment en 4G/5G).
- Version exacte d'iroh et API : à vérifier lors de l'implémentation (non vérifié ici).

## À la charge du développeur

Choix de la version d'iroh, détail des délais de bascule local/distant, forme exacte de l'écran
d'appairage, découpage en PR (ordre suggéré : spike de compilation, tunnel hôte+client avec test
en boucle locale, interface bureau, mobile).
