# Reemote : mémoire du projet

Application Rust légère de prise de contrôle à distance (écran, souris, clavier) et de réveil
Wake-on-LAN. Windows et macOS (hôte + client), Android et iOS (clients). Dépôt : NiTnEuQs/Reemote (public).

## Règles de travail (à respecter toujours)

- **Langue** : tout le texte visible (interface, messages, erreurs, README) est en français. Je réponds en français.
- **Pas de compilation automatique** après une modification pour la tester. Compiler et lancer les tests seulement avant une nouvelle version.
- **Pas de nouvelle version sans demande explicite.** Quand on la demande : monter les numéros de version, pousser sur `main`, puis l'utilisateur publie la release sur GitHub (la session ne peut ni créer de release ni pousser de tag, erreur 403). La CI joint alors les 4 fichiers.
- **Logique des numéros de version** : `année.mois.jour.patches` (sans zéro devant le mois ni le jour). Exemple : `2026.12.2.2` = version du 2 décembre 2026 avec 2 patches. Le dernier nombre compte les patches publiés le même jour (il repart à 0 ou 1 selon la convention choisie à chaque nouveau jour).
- Numéros de version à garder synchronisés : `Cargo.toml`, `mobile/core/Cargo.toml`, `mobile/android/app/build.gradle.kts` (versionName + versionCode), `mobile/ios/project.yml` (MARKETING_VERSION + CURRENT_PROJECT_VERSION).
- **Branches** : nom logique `type/sujet-court` (ex. `docs/versions-calendaires`, `feat/...`, `fix/...`), jamais un nom généré automatiquement.
- **Commits** : Conventional Commits **en anglais** (`feat:`, `fix:`, `docs:`, `chore:`, `refactor:`, `test:`, `ci:`), sujet à l'impératif, sans point final (ex. `fix: handle empty remote id`).
- **Flux de livraison** : une fois le travail commité, pousser automatiquement sans redemander (`git -c push.negotiate=true push -q -u origin <branche>`), ouvrir une PR vers `main`, puis activer le fusionnement automatique (`gh api repos/NiTnEuQs/Reemote/pulls/{n}/ccr/auto_merge -X PUT -f merge_method=squash`). Le titre de la PR suit aussi Conventional Commits, en anglais.
- Messages de commit : **pas de ligne `Co-Authored-By`**. Terminer par la ligne `Claude-Session` fournie par le système.
- **Pull requests** : ne jamais mentionner Claude dans le titre ni la description d'une PR (pas de `Co-Authored-By`, pas de ligne « Generated with Claude Code », pas de lien de session).
- README : version grand public uniquement (pas de section développeur), avec l'avertissement sur l'usage de l'IA.

## Architecture

- Desktop (`src/`) : `main.rs` (sous-commandes : aucune = interface, `host`, `indicator <pair>`, `wake <MAC>`, `uninstall-cleanup`), `config.rs` (fichier texte `reglages.txt`), `crypto.rs`, `host.rs`, `client.rs`, `system.rs`, `tray.rs` (icône barre des tâches / barre de menus de l'hôte, Windows et macOS), `frame.rs`, `proto.rs`, `tunnel.rs`, `attempts.rs`, `wol.rs`, `gui/` (egui/eframe 0.31 : `mod.rs`, `theme.rs`, `remote.rs`, `indicator.rs`), `tests.rs`.
- `mobile/core` : cœur Rust partagé (staticlib + cdylib + rlib). Réutilise `client, config, crypto, frame, proto, wol` du bureau via `#[path]`. `ffi.rs` + `include/reemote_core.h` pour iOS, `android.rs` (JNI, classe `fr.reemote.mobile.Core`) pour Android.
- `mobile/android` : Kotlin / Jetpack Compose, minSdk 26.
- `mobile/ios` : SwiftUI + UIKit, projet généré par XcodeGen (`project.yml`), iOS 16+.
- `packaging/` : Inno Setup (Windows), `make-dmg.sh` + `Info.plist` (macOS), scripts d'icônes Python (Pillow).
- CI : `.github/workflows/build.yml` (Windows + macOS universel) et `mobile.yml` (Android + iOS non signé). Déclenchés sur push, `release: published` et manuellement ; ils joignent les fichiers à la release.

## Protocole (résumé)

- Client → hôte : `TLC2` + nonce(16). Hôte → client : sel d'installation + sel de session + nonce hôte. Vérificateur = Argon2id(mot de passe, sel d'installation) ; clés de session dérivées par sens ; messages = longueur u32 + ChaCha20-Poly1305.
- Sondage de présence : `PING`+16 octets → `PONG`+octet « occupé ». Les anciens hôtes ferment la connexion : traités comme « allumé ».
- Écrans : l'hôte envoie `MSG_MONITORS` (liste + écran actif) ; le client répond `SelectMonitor(i)`. Les mobiles mémorisent la liste (`Session::monitors`) et proposent un menu « Écran » quand il y en a plusieurs.
- Une seule session à la fois (marqueur BUSY de 48 octets sinon).
- L'hôte ne stocke que le vérificateur. Le client mémorise (sel, clé) après une connexion réussie seulement.
- Écran : tuiles 64×64 différentielles, LZ4. Cmd et Ctrl sont échangés entre mac et non-mac.
- Le port (7878 par défaut) ne doit jamais être exposé sur Internet ; utiliser l'identifiant à distance (tunnel) ou un VPN.

## Connexion à distance (sans port ouvert ni VPN)

- `tunnel.rs` (iroh 1.6, QUIC, relais publics de secours) : seul module qui utilise tokio. L'hôte relaie chaque flux iroh vers `127.0.0.1:<port>` ; le client ouvre un écouteur local relié à l'hôte puis réutilise le protocole existant tel quel.
- Identité de l'hôte : clé `tunnel_secret` de `reglages.txt` ; l'identifiant public est écrit dans `hote.id` et affiché dans « Cet ordinateur ».
- Cible d'un ordinateur : `adresse#identifiant` (`client::spec` / `split_spec`). Réseau local d'abord (1,5 s), puis tunnel (`client::resolve_with`). Les mobiles passent la même chaîne.
- `attempts.rs` : limite globale d'essais de mot de passe (5 échecs, 60 s de blocage). Elle est globale car via le tunnel tous les clients arrivent de 127.0.0.1.
- Allumage (Wake-on-LAN) : réseau local seulement, jamais par le tunnel.
- Conception : `docs/superpowers/specs/2026-12-03-connexion-distante-design.md`.

## Mises à jour

Comparaison avec `https://api.github.com/repos/NiTnEuQs/Reemote/releases/latest` (`tag_name`, `html_url`). Bureau : toutes les 6 h, via `curl`. Android : télécharge l'APK. iOS : ouvre la page de la release.

## Environnement de la session

- Pas de réseau pour cargo, pip, npm : impossible de compiler les dépendances réelles ici. Les tests ont été faits avec des caisses de remplacement écrites à la main (`/tmp/t2`, `/tmp/t3`) ; la vraie validation se fait par la CI.
- `gh api` en REST seulement (pas de GraphQL).
- Les builds ne sont pas signés : avertissements SmartScreen et Gatekeeper ; l'installation iOS par sideloading expire au bout de 7 jours.
- AltStore PAL (UE, iOS 17.4+) : sans limite de 7 jours, mais exige une app notarisée par Apple et publiée dans une source PAL (compte développeur). Pas encore en place ; mentionné dans le README comme option future.

## Limites connues

Seul l'écran principal est partagé. Pas de presse-papiers, de transfert de fichiers ni de son. Ctrl+Alt+Suppr impossible. Un ordinateur sur l'écran de connexion apparaît « éteint » (Reemote ne répond pas). Rien n'a encore été testé sur de vrais appareils.
