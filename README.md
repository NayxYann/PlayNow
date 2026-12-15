# PlayNow

Un lanceur de jeux **simple** pour Windows et Linux, inspiré de [Playnite](https://github.com/JosefNemec/Playnite), mais réduit à l'essentiel :

- **Une seule bibliothèque** pour tous tes jeux installés : Steam, Epic, GOG, Battle.net, EA app, Ubisoft Connect, Xbox, Riot Games, Rockstar, itch.io, Heroic, Lutris, Bottles, les instances Minecraft de MultiMC / Prism Launcher, et les jeux que tu ajoutes toi-même.
- **Trois affichages**, comme dans l'explorateur de fichiers : grandes jaquettes, petites jaquettes, liste détaillée.
- **Programmes associés** : lance un outil en même temps qu'un jeu (ex. Porofessor avec League of Legends) et ferme-le à la fin.
- **Un clic sur la jaquette = le jeu démarre**, avec un bandeau qui montre où en est la partie.
- **Le launcher se ferme tout seul** quand tu quittes le jeu, après un délai réglable.
- **Jaquettes et icônes automatiques sans configuration** : images officielles (launcher, exécutable du jeu, boutiques Steam, Epic, GOG, Microsoft) ; en option, **SteamGridDB** avec une clé gratuite (Paramètres → Apparence) ; à la main : fichier, image collée, lien ou galerie SteamGridDB.
- **Raccourcis** : Ctrl+F (chercher), Entrée (lancer le seul jeu trouvé), Échap (effacer, fermer une fenêtre), F5 (relire les launchers).
- **Rangement par source**, temps de jeu, jeux récents.
- **Zone de notification** (un clic affiche, un autre cache) et **démarrage avec le système**.
- **Thèmes** : clair, sombre ou système × gris (par défaut), bleu, vert, rose ou **personnalisé** (n'importe quelle couleur). L'icône de l'application (fenêtre, barre des tâches, zone de notification) prend la couleur du thème, comme DualVoice.
- **Interface moderne et légère** : police Inter et icônes Lucide embarquées (environ 150 Ko en tout).

Écrit en Rust avec [egui](https://github.com/emilk/egui) : un seul exécutable, léger et rapide. Polices : [Inter](https://rsms.me/inter/) (OFL) et [Lucide](https://lucide.dev) (ISC), voir `assets/fonts`.

## Launchers pris en charge

| Launcher | Windows | Linux | Lancement | Fermeture auto |
|---|:-:|:-:|---|---|
| Steam | ✅ | ✅ | `steam://rungameid/…` | fermeture propre (`steam://exit`) |
| Epic Games | ✅ | via Heroic | `com.epicgames.launcher://…` | `EpicGamesLauncher.exe` |
| GOG | ✅ | via Heroic | exécutable du jeu, sans Galaxy | `GalaxyClient.exe` s'il s'est ouvert |
| Heroic (Epic + GOG) | ✅ | ✅ (natif + Flatpak) | `heroic://launch?…` | processus `heroic` |
| Lutris | — | ✅ (natif + Flatpak) | `lutris:rungameid/…` | processus `lutris` |
| Riot Games | ✅ | — | `RiotClientServices.exe --launch-product=…` | client Riot |
| Minecraft (MultiMC / Prism) | ✅ | ✅ (Prism natif + Flatpak, MultiMC) | `<launcher> -d <données> -l <instance>` | MultiMC / Prism |
| Battle.net | ✅ | — | `Battle.net.exe --exec="launch <code>"` | `Battle.net.exe` |
| EA app | ✅ | — | exécutable du jeu (`__Installer\installerdata.xml`) | `EADesktop.exe` |
| Ubisoft Connect | ✅ | — | `uplay://launch/<id>/0` | Ubisoft Connect |
| Xbox / Microsoft Store | ✅ | — | `shell:AppsFolder\<paquet>!<appli>` | — |
| Rockstar Games | ✅ | — | `Launcher.exe -launchTitleInFolder "<dossier>"` | Rockstar Games Launcher |
| itch.io | ✅ | ✅ | exécutable du jeu (dossier par défaut de l'appli itch) | — |
| Bottles | — | ✅ (natif + Flatpak) | `bottles-cli run -b <bouteille> -p <programme>` | — |
| Ajoutés à la main | ✅ | ✅ | le programme choisi, avec ses arguments | — |

Au **premier démarrage**, une page d'accueil montre les jeux trouvés launcher par launcher et permet de choisir les intégrations à activer. Les icônes des launchers sont celles des programmes installés sur l'ordinateur (PlayNow n'embarque aucun logo) ; à défaut, une vignette de couleur.

Toutes les intégrations sont **incluses et activées par défaut**. On désactive celles qu'on n'utilise pas dans *Intégrations → Vue d'ensemble*, avec un interrupteur par launcher, et on change leur ordre (celui de la bibliothèque) en glissant les cartes.

**Ajouter un jeu à la main** : *Ajouter un jeu* dans la barre latérale de la bibliothèque, ou glisser un programme sur la bibliothèque. Nom, programme, arguments (ex. la ROM d'un émulateur) et dossier de travail ; clic droit sur le jeu pour le modifier ou le retirer.

**Minecraft** : chaque instance de MultiMC ou de Prism Launcher devient un jeu. Prism installé normalement est trouvé tout seul. Sinon, comme dans Playnite, on indique le dossier du launcher dans *Intégrations → Minecraft* : on colle le chemin, ou on glisse le dossier dans la fenêtre. C'est indispensable pour MultiMC sous Windows, qui est portable. Les jaquettes des instances sont cherchées sous le nom « Minecraft ».

## Utilisation

- **Clic** sur une jaquette : lance le jeu. En liste, c'est un **double-clic** ou le bouton ▶ au survol.
- **Clic droit** : jouer ou arrêter le suivi, **Jaquette et icône…**, programmes associés, ouvrir le dossier du jeu.
- **Boutons d'affichage** (en haut) : grandes jaquettes (avec l'icône officielle du jeu dans le coin), petites jaquettes, ou liste compacte (icône officielle, source, temps de jeu, dernière partie).

### Porofessor (jeux Riot)

Dans *Intégrations → Riot Games* : un interrupteur **« Lancer Porofessor avec les jeux Riot »** (désactivé par défaut) et une case par jeu Riot pour choisir avec lesquels il démarre. **League of Legends et Teamfight Tactics** sont toujours proposés et cochés par défaut, car Porofessor est compatible avec les deux.

PlayNow trouve tout seul :
- la **version autonome** (dossier d'installation habituel) ;
- la **version Overwolf** (`OverwolfLauncher.exe -launchapp … -from-desktop`) ;
- à défaut, un **raccourci** « Porofessor » sur le Bureau ou dans le menu Démarrer.

On peut aussi indiquer l'emplacement : exécutable, dossier ou raccourci (à coller ou glisser-déposer). La page affiche ce qui a été trouvé. « Fermer Porofessor à la fin de la partie » ne fonctionne qu'avec la version autonome : fermer Overwolf fermerait aussi ses autres applications. Si Porofessor est activé mais introuvable, le jeu se lance quand même, avec un message.

### Programmes associés

*Clic droit → Programmes associés…* : on ajoute un ou plusieurs programmes (chemin du `.exe`, ou glisser-déposer). Ils démarrent avec le jeu, sauf s'ils sont déjà ouverts. Si « Fermer à la fin » est coché, ils se ferment quand la partie se termine. Ils ne sont jamais pris pour le jeu lui-même, même s'ils sont dans son dossier.
- **Survol** : temps de jeu et date de la dernière partie.
- **Barre latérale** : *Tous les jeux* (groupés par source), *Récents*, puis une entrée par source.
- **Tri** : nom, dernière partie, temps de jeu.

### Pendant une partie

Un bandeau en haut de la bibliothèque, et un badge sur la jaquette, indiquent l'étape en cours :

| Étape | Affichage | Action possible |
|---|---|---|
| Lancement | « Lancement via Steam… en attente du jeu » + chrono (au-delà de 30 s : « mise à jour possible ») | Arrêter le suivi |
| En cours | point vert + temps de jeu en direct | Arrêter le suivi |
| Fermeture du launcher | compte à rebours (20 s par défaut) + barre de progression | **Fermer maintenant** · Garder ouvert |
| Fin | message dans la barre d'état (durée, launcher fermé ou non) | — |

**Plusieurs jeux du même launcher** : PlayNow compte les jeux lancés ou en cours pour chaque launcher. Si tu lances un autre jeu Steam pendant le compte à rebours, la fermeture est annulée (« Steam reste ouvert : un autre jeu Steam est lancé »). Steam n'est fermé qu'à la fin du dernier jeu. Relancer le même jeu pendant son compte à rebours annule aussi la fermeture et relance le jeu.

À la fin, la barre d'état dit toujours ce qui s'est passé pour le launcher : fermé, laissé ouvert (et pourquoi : réglage désactivé, déjà ouvert avant, bouton « Garder ouvert »), ou fermeture impossible.

Pour repérer le jeu, PlayNow regarde les processus lancés depuis son dossier d'installation. Pour Steam, il demande aussi directement à Steam quel jeu tourne (`RunningAppID`). Steam est d'abord fermé proprement (`steam://exit`, puis `steam -shutdown`), et arrêté de force seulement s'il refuse. Chaque étape est notée dans le **journal** (*Paramètres → À propos → Ouvrir le journal*).

Selon les réglages, PlayNow se **réduit** ou se **cache dans la zone de notification** quand le jeu apparaît, puis **revient au premier plan dès que le jeu se ferme** (avant la fermeture du launcher, pour voir le compte à rebours). Le temps de jeu de chaque partie est ajouté au total du jeu.

### Jaquettes et icônes

Chaque jeu a une **jaquette** et une **icône**. *Clic droit → Jaquette et icône…* ouvre une fenêtre avec une case pour chacune : l'aperçu, sa taille en pixels, son origine (*Automatique* ou *Choisie*) et les actions :

| Bouton | Action |
|---|---|
| Fichier… | Une image de l'ordinateur (pour l'icône, on peut aussi choisir un `.exe` : son icône est extraite) |
| Coller | Une image copiée (clic droit → *Copier l'image* dans le navigateur, capture d'écran…) ou un lien d'image copié |
| Automatique | Remettre l'image officielle |
| Retirer | Ne plus afficher d'image |
| Chercher sur Google Images | Ouvre `"Nom du jeu" cover` (ou `icon`) dans le navigateur ; on copie l'image voulue puis on clique sur *Coller* |
| Lien d'une image | Coller ou taper une adresse `https://…`, puis ✓ |

On peut aussi **glisser un fichier** sur une case. PlayNow ne fait aucune recherche d'images lui-même.

Les images sont gardées entières (réduites seulement si elles sont très grandes) : une image paysage reste paysage. Dans la grille, la jaquette est recadrée pour remplir la carte, comme dans Playnite.

**Automatiquement, sans clé ni compte :**
- **icône** : l'icône officielle du jeu, c'est-à-dire le fichier fourni par le launcher (`.ico` de GOG et de Riot, icônes de Lutris et de MultiMC), l'icône **extraite de l'exécutable du jeu** (ça marche aussi sous Linux pour les jeux Windows), ou l'icône Steam ;
- **jaquette** : la jaquette du launcher (Lutris), celle du client Steam sur ton disque, puis les images officielles de la boutique Steam (y compris pour les jeux Epic ou GOG qui existent sur Steam sous le même nom) ;
- une image choisie à la main n'est jamais remplacée automatiquement. Ce qui n'a pas été trouvé est noté dans le journal.

## Réglages

Comme dans Playnite, ils sont séparés en deux zones.

Les trois boutons en haut à droite (📚 Bibliothèque, ⚙ Paramètres, 🧩 Intégrations) permettent de passer d'une zone à l'autre en un clic.

**⚙ Paramètres** (l'application) :
- *Général* : démarrer avec Windows ou la session, démarrer caché, icône dans la zone de notification, action du bouton fermer (×) : réduire dans la zone de notification ou quitter complètement.
- *Lancement des jeux* : que faire de la fenêtre au lancement (rien, réduire, cacher) et la réafficher à la fin.
- *Apparence* : mode **Système / Clair / Sombre** et **couleur** (Gris en premier et par défaut, Bleu, Vert, Rose, Personnalisé). La couleur change toute l'ambiance (fonds, panneaux, cartes, accents). *Personnalisé* construit toute la palette à partir d'une seule couleur (pastilles prêtes à l'emploi + sélecteur libre), ajustée automatiquement pour que le texte reste lisible. On y règle aussi la taille et le format des jaquettes.
- *Jaquettes* : attribution automatique, chercher les images manquantes, re-télécharger.
- *À propos* : version, dossier des données, journal.

**🧩 Intégrations** (vue d'ensemble avec un interrupteur par launcher, puis un écran par launcher) :
- importer ou non ses jeux ;
- le fermer automatiquement après la partie (activé par défaut) ;
- **délai avant fermeture en secondes**, 20 s par défaut, pour laisser la synchro cloud se terminer ;
- ne le fermer que s'il n'était pas déjà ouvert avant (désactivé par défaut).

### Zone de notification

Un **clic** sur l'icône affiche PlayNow, un **second clic** le cache. Le **clic droit** ouvre le menu : Afficher, les 5 jeux récents, Quitter.

#### Sous Linux

PlayNow utilise le protocole *StatusNotifierItem*, sans GTK. Il est pris en charge nativement par KDE, XFCE, Cinnamon et Budgie. Sous **GNOME**, il faut l'extension [AppIndicator](https://extensions.gnome.org/extension/615/appindicator-support/), déjà installée sur Ubuntu et Fedora. Si l'icône ne peut pas être créée, PlayNow le signale dans les paramètres et ne se cache jamais.

Le démarrage automatique crée `~/.config/autostart/playnow.desktop` sous Linux, et une entrée dans `HKCU\…\Run` sous Windows.

## Installation

Les versions officielles sont sur la page [Releases](https://github.com/NayxYann/PlayNow/releases) :

| Fichier | Système | Utilisation |
|---|---|---|
| `PlayNow-Setup-<version>.exe` | Windows 10 / 11 | installeur : double-clic, sans droits administrateur ; ferme PlayNow s'il est ouvert. Désinstallation depuis Paramètres → Applications, qui propose aussi d'effacer la bibliothèque, les jaquettes et les réglages |
| `PlayNow-x86_64.AppImage` | Linux | `chmod +x PlayNow-x86_64.AppImage` puis double-clic (ou `./PlayNow-x86_64.AppImage`) |
| `PlayNow-linux-x64.tar.gz` | Linux | décompresser, lancer `./playnow` |

Entre deux versions, chaque push compile aussi Windows et Linux : onglet **Actions** → dernier build → *Artifacts*.

### Publier une version

1. Mettre le numéro dans `Cargo.toml` (`version = "1.0.0"`) et les nouveautés dans `RELEASE_NOTES.md`.
2. Onglet **Actions** → **Release** → **Run workflow** → numéro de version (`1.0.0`). Cocher « Remplacer » pour refaire une version déjà publiée.

Le workflow vérifie que le numéro correspond à `Cargo.toml`, lance les tests, compile Windows et Linux, fabrique l'installeur Windows (`packaging/windows/playnow.iss`, Inno Setup) et l'AppImage (`packaging/linux/build-appimage.sh`), puis crée le tag `v1.0.0` et la release avec ses fichiers.

### Compiler soi-même

Il faut [Rust](https://rustup.rs) (stable).

```bash
cargo run --release
```

Sous Linux, il faut aussi les bibliothèques d'affichage (Debian/Ubuntu) :

```bash
sudo apt install libxkbcommon-dev libwayland-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev
```

Diagnostic : `playnow --scan` affiche dans le terminal les jeux détectés et leur dossier.

## Données

- Windows : `%APPDATA%\PlayNow\`
- Linux : `~/.local/share/PlayNow/`

On y trouve `library.json` (bibliothèque, temps de jeu), `settings.json` (réglages), `playnow.log` (journal) et `covers/` (jaquettes, réduites à 400×600 au maximum).

## Organisation du code

```
src/
├── main.rs        point d'entrée (+ --scan, --autostart)
├── app.rs         interface : bibliothèque, bandeau de partie, Paramètres, Intégrations
├── model.rs       Game, Source, LaunchMethod
├── config.rs      réglages (application + intégrations) et bibliothèque (JSON)
├── runner.rs      lancement, suivi du processus, compte à rebours, fermeture du launcher
├── covers.rs      jaquettes et icônes : sources officielles, automatique, cache
├── clipboard.rs   « Coller » : image ou lien d'image copié
├── exeicon.rs     icône officielle extraite de l'exécutable du jeu
├── textures.rs    chargement des jaquettes en mémoire graphique
├── theme.rs       modes clair / sombre / système, palettes, couleur personnalisée
├── porofessor.rs  détection et lancement de Porofessor (autonome, Overwolf, raccourci)
├── fonts.rs       polices embarquées (Inter + icônes Lucide, voir assets/fonts)
├── icons.rs       caractères des icônes Lucide
├── tray.rs        zone de notification (Windows : tray-icon, Linux : ksni)
├── autostart.rs   démarrage avec le système
├── icon.rs        icône de l'application, dessinée par le code
└── scan/          un fichier par launcher : steam, epic, gog, riot, heroic, lutris, multimc (+ lecteur VDF)
```

Pour ajouter un launcher : un fichier dans `scan/` qui renvoie des `Game`, une entrée dans `Source`, et il apparaît automatiquement dans les Intégrations.

## Tests

```bash
cargo test                 # tests rapides
cargo test -- --ignored --test-threads=1   # simule des parties, faux launchers et programmes associés (Linux, ~2 min)
```
