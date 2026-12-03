# Reemote

Allumez un ordinateur à distance (Wake-on-LAN) et prenez-en le contrôle : écran, souris et clavier.
Une application Rust légère pour Windows et macOS, et des apps Android et iOS pour piloter vos
ordinateurs depuis votre téléphone.

![icône](assets/icon.png)

## Installation (utilisateurs)

| Système | Fichier | Installation |
|---|---|---|
| Windows 10/11 | `Reemote-Setup.exe` | Double-cliquez, puis suivez l'assistant. Le pare-feu est réglé automatiquement. |
| macOS 11+ (Intel et Apple Silicon) | `Reemote.dmg` | Double-cliquez, puis glissez **Reemote** dans **Applications**. |
| Android 8+ | `Reemote.apk` | Ouvrez le fichier sur le téléphone, autorisez « installer des applis inconnues » si demandé, puis **Installer**. |
| iPhone / iPad (iOS 16+) | `Reemote.ipa` | Voir « Installer sur iPhone » ci-dessous. |

**Premier lancement sur Mac** : l'application n'est pas notarisée par Apple. Faites un clic droit
sur l'app, puis **Ouvrir**. Sur macOS 15, l'autorisation se donne dans Réglages Système →
Confidentialité et sécurité → **Ouvrir quand même**. Il faut le faire une seule fois.

## Utilisation

### Sur l'ordinateur à contrôler : onglet « Cet ordinateur »

1. Définissez un mot de passe.
2. Activez **Accès à distance**.
3. Activez **Démarrer avec l'ordinateur**. C'est indispensable pour se connecter juste après
   l'avoir allumé à distance.
4. Notez l'**adresse IP** et l'**adresse MAC** affichées (boutons « Copier »).
5. Sur Mac, cliquez sur **Enregistrement de l'écran** et **Accessibilité**, puis autorisez Reemote.

Pendant une prise de contrôle, une petite fenêtre « Contrôle à distance actif » reste affichée sur
l'ordinateur contrôlé. La fermer coupe immédiatement la connexion.

### Depuis l'autre ordinateur : onglet « Mes ordinateurs »

1. Cliquez sur **Ajouter un ordinateur**, puis saisissez un nom, l'IP et la MAC (facultative).
2. Utilisez **Se connecter**, **Allumer**, ou **Allumer et connecter** (allume puis se connecte dès
   que l'ordinateur a démarré, 4 min max).
3. Le mot de passe peut être mémorisé. Dans ce cas, seule une clé dérivée est stockée, jamais le
   mot de passe lui-même.
4. Dans la session, vous disposez du **plein écran** et de **Déconnecter**. Le clavier suit votre
   disposition (AZERTY, etc.), et Cmd sur Mac devient Ctrl sur PC (et inversement).

### Depuis un téléphone (Android, iPhone)

Les apps mobiles servent de **Reemote**. Elles allument et contrôlent vos PC et Mac ; le
téléphone lui-même ne peut pas être contrôlé. iOS l'interdit à toutes les apps. Sur Android, ce
serait possible, mais ce n'est pas encore fait.

L'écran distant se pilote comme le **pavé tactile** d'un ordinateur portable :

| Geste | Action |
|---|---|
| Glisser un doigt | Déplace le pointeur |
| Toucher | Clic gauche |
| Toucher à deux doigts | Clic droit |
| Appui long puis glisser | Glisser-déposer |
| Glisser à deux doigts | Défilement |
| Pincer | Zoom (la vue suit le pointeur) |

En haut de l'écran : le bouton **Clavier**, et une barre avec Ctrl, Alt, Maj, Échap, Tab, les
flèches, Suppr et Entrée. Ctrl, Alt et Maj restent « collés » pour la touche suivante : par exemple,
**Ctrl** puis **c**. Sur un Mac, Ctrl devient automatiquement Cmd.

### Installer sur iPhone

Apple n'autorise pas l'installation directe d'un fichier sur iPhone. Quatre possibilités :

1. **Gratuit** : avec [Sideloadly](https://sideloadly.io) ou [AltStore](https://altstore.io)
   sur votre ordinateur, installez `Reemote.ipa` avec votre identifiant Apple.
   L'app doit être réinstallée tous les 7 jours (limite d'Apple pour les comptes gratuits).
2. **Gratuit, avec un Mac** : ouvrez le projet dans Xcode (voir plus bas), branchez l'iPhone, puis
   cliquez sur ▶. Même limite de 7 jours.
3. **Dans l'Union européenne : AltStore PAL** (iOS 17.4 ou plus récent). Cette boutique alternative,
   autorisée par la réglementation européenne, installe les apps sans la limite de 7 jours. Pour que
   Reemote y figure, l'app doit être validée (« notarisée ») par Apple et publiée dans une source
   AltStore PAL, ce qui demande un compte Apple Developer. Ce n'est pas encore le cas : en attendant,
   utilisez l'une des autres solutions.
4. **Compte Apple Developer (99 €/an)** : distribution par **TestFlight**, ou publication sur l'App
   Store. Pas de limite de durée, installation en un clic.

**Allumer un ordinateur depuis l'iPhone** : iOS bloque les envois « en diffusion » nécessaires au
réveil tant qu'Apple n'a pas accordé l'autorisation spéciale *Multicast Networking* à l'app (demande
gratuite pour les comptes développeur). Sans elle, l'app envoie le signal directement à l'adresse
de l'ordinateur. Ça fonctionne avec beaucoup de box, mais pas toutes. Au premier lancement, acceptez
aussi l'accès au **réseau local**.

## Se connecter de n'importe où

Pas besoin d'ouvrir de port sur votre box ni d'installer un VPN.

1. Sur l'ordinateur à contrôler, ouvrez l'onglet **Cet ordinateur** : un **identifiant à distance** s'affiche. Copiez-le.
2. Sur l'autre appareil, ajoutez l'ordinateur (ou modifiez-le) et collez l'identifiant dans **Identifiant à distance**. L'adresse IP devient facultative.
3. Ensuite, un clic suffit : Reemote essaie d'abord le réseau local, puis la connexion à distance.

À savoir :
- La connexion passe par des serveurs relais publics uniquement pour mettre les deux appareils en relation. Ils ne voient rien de ce qui s'affiche ni de ce que vous tapez.
- En 4G/5G ou sur certains réseaux stricts, la connexion directe est impossible et le trafic passe par un relais : l'affichage peut être plus lent.
- **Ne publiez pas votre identifiant.** Le mot de passe reste obligatoire, et après 5 échecs de suite les connexions sont bloquées pendant une minute.
- L'**allumage à distance** n'est pas possible depuis l'extérieur : un ordinateur éteint ne peut pas être joint. Le réveil ne fonctionne que sur le même réseau.
- L'ordinateur doit être allumé et Reemote lancé pour accepter une connexion à distance.

## Configurer le réveil (Wake-on-LAN)

Un ordinateur éteint ne fait tourner aucun logiciel : c'est sa carte réseau qui attend le
« paquet magique ». À régler une fois :

- **PC**
  - BIOS/UEFI : activez « Wake on LAN » / « Power On by PCI-E ».
  - Gestionnaire de périphériques → carte réseau → *Gestion de l'alimentation* : cochez
    « Autoriser ce périphérique à sortir l'ordinateur de la veille » et « Seul un paquet magique ».
  - Onglet *Avancé* : activez « Wake on Magic Packet ».
  - Désactivez le *Démarrage rapide* (Options d'alimentation).
- **Mac** : Réglages → Batterie / Énergie → « Réactiver pour l'accès au réseau ». Un Mac se réveille
  de la **veille**, pas d'un arrêt complet.
- **Câble Ethernet conseillé** : le réveil en Wi-Fi est rarement pris en charge.
- Le réveil fonctionne sur le **réseau local**. Depuis l'extérieur, il faut un appareil allumé sur
  place pour relayer le paquet (une box compatible, un Raspberry Pi…).

**Session Windows ou macOS** : l'hôte démarre à l'ouverture de session. Il ne voit donc pas
l'écran de connexion. Activez l'ouverture de session automatique si vous voulez vous connecter
juste après le réveil.

## Mémoire et performances

- **Hôte au repos** (en arrière-plan, sans fenêtre) : quelques Mo de RAM, 0 % CPU.
- **Pendant une session** : environ 16 Mo pour l'image en 1080p côté hôte. L'option
  « Résolution réduite » divise ce chiffre par 4.
- Seules les zones de l'écran qui changent sont envoyées, compressées en LZ4. Côté client, elles
  sont copiées directement dans la carte graphique.
- L'interface (egui) n'est ouverte que lorsque vous l'utilisez. Elle n'est pas nécessaire pour que
  l'hôte fonctionne.

## Sécurité

- Connexion chiffrée en ChaCha20-Poly1305. Les clés viennent du mot de passe via Argon2id.
- L'hôte ne stocke pas le mot de passe, seulement une clé dérivée.
- Un mauvais mot de passe ralentit la tentative suivante de 2 secondes.
- Après 5 mots de passe faux d'affilée, les connexions sont bloquées pendant une minute.
- **N'ouvrez pas le port 7878 sur Internet.** Pour un accès depuis l'extérieur, utilisez l'identifiant
  à distance (voir « Se connecter de n'importe où »), qui ne demande aucun port ouvert.

## Limites actuelles

- Seul l'écran principal est partagé.
- Pas de presse-papiers partagé, pas de transfert de fichiers, pas de son.
- Une connexion à la fois.
- Ctrl+Alt+Suppr ne peut pas être envoyé.

## Avertissement : développé avec l'IA

Ce projet a été conçu et écrit avec l'aide d'une intelligence artificielle (Claude, d'Anthropic).
Le code est fourni tel quel, sans garantie : il n'a pas fait l'objet d'un audit de sécurité
indépendant et n'a été testé que sur un nombre limité d'appareils. Comme il permet de prendre le
contrôle d'un ordinateur, utilisez-le sur des réseaux de confiance, choisissez un mot de passe
solide et n'exposez jamais le port de l'application sur Internet. Vous l'utilisez à vos risques.
