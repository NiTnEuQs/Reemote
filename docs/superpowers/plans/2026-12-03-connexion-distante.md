# Connexion à distance : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal :** se connecter à un hôte depuis n'importe quel réseau, sans port ouvert ni VPN, en un clic après un appairage unique.

**Architecture :** un tunnel iroh (QUIC, traversée de NAT, relais public de secours) transporte les octets du protocole existant. L'hôte relaie chaque flux iroh vers `127.0.0.1:<port>` ; le client ouvre un écouteur local relié à l'hôte puis réutilise `client::connect` sur cette adresse locale. `host.rs` et `proto.rs` ne changent pas.

**Tech Stack :** Rust, iroh (+ tokio confiné à `src/tunnel.rs`), egui 0.31, Kotlin/Compose, SwiftUI.

**Spec :** `docs/superpowers/specs/2026-12-03-connexion-distante-design.md`

## Global Constraints

- Tout texte visible est en français.
- Aucune compilation locale : cargo n'a pas de réseau dans la session ; la validation se fait par la CI (`installateurs`, `apps-mobiles`). Les tests s'écrivent quand même et la CI les lance.
- Le code existant est synchrone ; tokio reste dans `src/tunnel.rs` (API publique synchrone).
- `mobile/core` réutilise `client, config, crypto, frame, proto, wol` via `#[path]` : tout nouveau module partagé doit compiler pour Android et iOS.
- L'hôte ne fait que des connexions sortantes : aucun nouvel écouteur sur Internet.
- Le mot de passe reste vérifié par l'hôte ; le relais ne voit que du chiffré.
- Version exacte d'iroh et API : à vérifier au moment du spike (non vérifiées dans la conception).
- Branches `type/sujet`, commits Conventional Commits en français, pas de nouvelle version sans demande.

## Review Focus

- Identifiant d'hôte mal saisi ou invalide : message d'erreur clair, pas de blocage ni de panique.
- Hôte injoignable (éteint, hors ligne) en mode distant : délai raisonnable puis état « éteint », pas de gel de l'interface.
- Connexion locale disponible et distante aussi : le local doit gagner, sans doublon d'ordinateur.
- Essais de mot de passe répétés depuis Internet : blocage temporaire côté hôte.
- Coupure réseau en pleine session (passage Wi-Fi/4G) : fin propre de la session et hôte à nouveau disponible (marqueur BUSY libéré).

---

### Task 1: Spike de compilation iroh

**Files :**
- Modify : `Cargo.toml`, `mobile/core/Cargo.toml`
- Create : `src/tunnel.rs` (squelette), branche `feat/connexion-distante`

**Interfaces :**
- Produces : dépendance `iroh` (+ `tokio`) résolue et compilant sur Windows, macOS, Android, iOS.

- [ ] **Step 1 :** ajouter iroh et tokio aux deux `Cargo.toml` (version actuelle d'iroh à vérifier ; `default-features` réduites au nécessaire) ; `mod tunnel;` dans `src/main.rs`, et `#[path]` correspondant dans `mobile/core/src/lib.rs`.
- [ ] **Step 2 :** pousser la branche et lire la CI : les 4 plateformes doivent compiler. Noter la taille des binaires avant/après dans le message de commit.
- [ ] **Step 3 :** si la CI échoue sur mobile pour une raison propre à iroh, s'arrêter et remonter à l'utilisateur (repli prévu : option C du design).
- [ ] **Step 4 :** commit `chore: ajouter iroh pour la connexion à distance`.

### Task 2: Tunnel hôte et client

**Files :**
- Modify : `src/tunnel.rs`
- Test : `src/tests.rs`

**Interfaces :**
- Produces :
  - `pub struct HostTunnel { pub fn id(&self) -> String }` ; `pub fn start_host_tunnel(secret: [u8; 32], port: u16) -> Result<HostTunnel>` : lance un thread tokio, accepte les flux iroh et les relaie vers `127.0.0.1:port` ; se ferme quand `HostTunnel` est abandonné.
  - `pub fn open_client_tunnel(host_id: &str) -> Result<SocketAddr>` : écouteur `127.0.0.1:0`, chaque connexion TCP entrante est reliée à un flux iroh vers l'hôte ; renvoie l'adresse locale.
  - `pub fn new_secret() -> [u8; 32]`.

- [ ] **Step 1 :** écrire `tunnel_relaie_octets_en_boucle` : un petit serveur TCP d'écho sur `127.0.0.1:0`, `start_host_tunnel(new_secret(), port_echo)`, `open_client_tunnel(&host.id())`, envoyer `b"salut"` et vérifier que `b"salut"` revient.
- [ ] **Step 2 :** écrire `identifiant_invalide_renvoie_erreur` : `open_client_tunnel("pas-un-id")` renvoie `Err` sans paniquer.
- [ ] **Step 3 :** implémenter les trois fonctions dans `src/tunnel.rs` ; copie bidirectionnelle avec fermeture propre des deux côtés quand l'un se ferme.
- [ ] **Step 4 :** pousser et vérifier que ces tests passent dans la CI.
- [ ] **Step 5 :** commit `feat: tunnel iroh entre l'hôte et le client`.

### Task 3: Réglages, démarrage côté hôte et limite d'essais

**Files :**
- Modify : `src/config.rs`, `src/host.rs`
- Test : `src/tests.rs`

**Interfaces :**
- Consumes : `tunnel::start_host_tunnel`, `tunnel::new_secret`.
- Produces : `Config.tunnel_secret: Option<[u8; 32]>` (clé `tunnel_secret` dans `reglages.txt`, créée au premier démarrage) ; `host::tunnel_id() -> Option<String>` (identifiant affichable).

- [ ] **Step 1 :** test `reglages_conservent_la_cle_du_tunnel` : écriture puis relecture de `reglages.txt` donne le même secret (sur le modèle des tests de config existants).
- [ ] **Step 2 :** test `echecs_repetes_bloquent_temporairement` : après 5 mots de passe faux consécutifs de la même source, la session suivante est refusée pendant 60 s (fonction pure `attempts::allow(now) -> bool` testée avec une horloge injectée).
- [ ] **Step 3 :** démarrer le tunnel dans `host::run` et garder `HostTunnel` vivant ; brancher la limite d'essais dans `handle` avant la vérification du mot de passe.
- [ ] **Step 4 :** vérifier en CI ; commit `feat: l'hôte joignable via le tunnel, avec limite d'essais`.

### Task 4: Affichage de l'identifiant sur l'hôte

**Files :**
- Modify : `src/gui/mod.rs`

**Interfaces :**
- Consumes : `host::tunnel_id()`.

- [ ] **Step 1 :** dans l'écran de l'hôte, afficher « Identifiant de cet ordinateur » avec un bouton Copier et un QR (si une petite bibliothèque QR compile ; sinon texte seul et le dire dans la PR).
- [ ] **Step 2 :** ajouter la mention « Ne publiez pas cet identifiant ; le mot de passe reste nécessaire ».
- [ ] **Step 3 :** commit `feat: afficher l'identifiant de l'hôte`.

### Task 5: Client bureau : local d'abord, puis distant

**Files :**
- Modify : `src/config.rs` (ordinateur mémorisé : champ `remote_id: Option<String>`), `src/client.rs`, `src/gui/mod.rs`
- Test : `src/tests.rs`

**Interfaces :**
- Consumes : `tunnel::open_client_tunnel`.
- Produces : `client::resolve_target(addr: &str, remote_id: Option<&str>) -> Result<String>` : tente l'adresse locale (délai 1,5 s, comme `probe`) puis l'identifiant distant ; renvoie l'adresse à passer à `connect`.

- [ ] **Step 1 :** test `resolve_prefere_le_local` : un écouteur local joignable renvoie son adresse sans ouvrir de tunnel (tunnel injecté par une closure).
- [ ] **Step 2 :** test `resolve_bascule_sur_distant` : adresse locale injoignable, `remote_id` présent, renvoie l'adresse du tunnel.
- [ ] **Step 3 :** implémenter `resolve_target` et l'utiliser dans `connect` et `probe` ; champ « Identifiant distant (facultatif) » à l'ajout d'un ordinateur ; état « éteint » après le délai si rien ne répond, sans bloquer l'interface (appel hors du fil d'interface).
- [ ] **Step 4 :** CI ; commit `feat: connexion distante côté client bureau`.

### Task 6: Mobiles

**Files :**
- Modify : `mobile/core/src/ffi.rs`, `mobile/core/include/reemote_core.h`, `mobile/core/src/android.rs`, vues Android et iOS d'ajout d'un ordinateur

**Interfaces :**
- Consumes : `client::resolve_target`.
- Produces : paramètre `remote_id` (chaîne facultative) dans la connexion et le sondage, côté FFI et JNI.

- [ ] **Step 1 :** passer `remote_id` à travers `ffi.rs` / `android.rs` jusqu'à `resolve_target`.
- [ ] **Step 2 :** champ de saisie de l'identifiant (collage ; scan de QR si faisable) dans les écrans Android et iOS, mémorisé avec l'ordinateur.
- [ ] **Step 3 :** CI `apps-mobiles` verte ; commit `feat: connexion distante sur mobile`.

### Task 7: Documentation

**Files :**
- Modify : `README.md`, `CLAUDE.md`

- [ ] **Step 1 :** README (grand public) : section « Se connecter de n'importe où », sans jargon, avec la limite 4G/relais et le rappel qu'allumer à distance reste impossible.
- [ ] **Step 2 :** CLAUDE.md : mettre à jour l'architecture (`tunnel.rs`), le protocole (tunnel iroh) et la règle sur l'exposition du port.
- [ ] **Step 3 :** commit `docs: connexion à distance`.
