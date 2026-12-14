# PlayNow

Un lanceur de jeux **simple** pour Windows et Linux, inspiré de [Playnite](https://github.com/JosefNemec/Playnite), mais réduit à l'essentiel :

- **Une seule bibliothèque** pour tous tes jeux installés : Steam, Epic, GOG, Riot Games, Heroic, Lutris et les instances Minecraft de MultiMC / Prism Launcher.
- **Trois affichages**, comme dans l'explorateur de fichiers : grandes jaquettes, petites jaquettes, liste détaillée.
- **Programmes associés** : lance un outil en même temps qu'un jeu (ex. Porofessor avec League of Legends) et ferme-le à la fin.
- **Un clic sur la jaquette = le jeu démarre**, avec un bandeau qui montre où en est la partie.
- **Le launcher se ferme tout seul** quand tu quittes le jeu, après un délai réglable.
- **Jaquettes automatiques sans configuration** : jaquette du client Steam, image officielle de la boutique Steam, ou recherche d'images « nom du jeu cover » comme Playnite.
- **Rangement par source**, temps de jeu, jeux récents.
- **Zone de notification** (un clic affiche, un autre cache) et **démarrage avec le système**.
- **Thèmes** : clair, sombre ou système × gris (par défaut), bleu, vert, rose ou **personnalisé** (n'importe quelle couleur). L'icône de l'application et celle de la zone de notification prennent la couleur du thème.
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

Toutes les intégrations sont **incluses et activées par défaut**. On désactive celles qu'on n'utilise pas dans *Intégrations → Vue d'ensemble*, avec un interrupteur par launcher.

**Minecraft** : chaque instance de MultiMC ou de Prism Launcher devient un jeu. Prism installé normalement est trouvé tout seul. Sinon, comme dans Playnite, on indique le dossier du launcher dans *Intégrations → Minecraft* : on colle le chemin, ou on glisse le dossier dans la fenêtre. C'est indispensable pour MultiMC sous Windows, qui est portable. Les jaquettes des instances sont cherchées sous le nom « Minecraft ».

## Utilisation

- **Clic** sur une jaquette : lance le jeu. En liste, c'est un **double-clic** ou le bouton ▶ au survol.
- **Clic droit** : jouer ou arrêter le suivi, changer la jaquette, jaquette automatique, retirer la jaquette, programmes associés, ouvrir le dossier du jeu.
- **Boutons d'affichage** (en haut) : grandes jaquettes, petites jaquettes, ou liste compacte (petite icône carrée, source, temps de jeu, dernière partie).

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

Selon les réglages, PlayNow se **réduit** ou se **cache dans la zone de notification** quand le jeu apparaît, puis **revient** à la fin de la partie. Le temps de jeu de chaque partie est ajouté au total du jeu.

### Jaquettes

Aucune clé ni compte n'est nécessaire. Ordre de recherche :

1. **Jeu Steam, sur ton disque** : PlayNow reprend la jaquette que le client Steam a déjà téléchargée (`Steam/appcache/librarycache`).
2. **Jeu Steam, en ligne** : l'API publique de la boutique donne l'adresse exacte des images. C'est indispensable pour les jeux récents (ex. *Far Far West*), dont les images ont une adresse unique : les anciennes adresses « devinées » ne fonctionnent plus pour eux.
3. **Boutique Steam par nom** : la plupart des jeux Epic, GOG ou Lutris existent aussi sur Steam, PlayNow récupère alors leur jaquette officielle. En mode automatique, seul un nom identique est accepté. Cette étape est **sautée pour les jeux Riot et les instances Minecraft**, qui ne sont pas sur Steam.
4. **Recherche d'images sur Internet, comme Playnite** : *« nom du jeu cover »* (*« Minecraft cover »* pour une instance), **sans filtre de format**, sur DuckDuckGo, puis Qwant, puis Bing si les précédents ne donnent rien. Les images qui ont déjà la bonne forme passent en premier, sinon l'image est recadrée. Ce comportement se désactive dans *Paramètres → Jaquettes*.
5. **Wikipédia** en dernier recours : l'image principale de l'article du jeu.

Si aucune jaquette n'est trouvée, le journal indique la réponse de chaque source.

Dans la fenêtre « Changer la jaquette », chaque vignette indique sa source et sa taille. Tu peux modifier la recherche, coller un lien ou un chemin, ou **glisser-déposer** une image. Une jaquette choisie à la main n'est jamais remplacée automatiquement. Les jaquettes introuvables sont notées dans le journal.

## Réglages

Comme dans Playnite, ils sont séparés en deux zones.

Les trois boutons en haut à droite (📚 Bibliothèque, ⚙ Paramètres, 🧩 Intégrations) permettent de passer d'une zone à l'autre en un clic.

**⚙ Paramètres** (l'application) :
- *Général* : démarrer avec Windows ou la session, démarrer caché, icône dans la zone de notification, fermer la fenêtre pour la cacher.
- *Lancement des jeux* : que faire de la fenêtre au lancement (rien, réduire, cacher) et la réafficher à la fin.
- *Apparence* : mode **Système / Clair / Sombre** et **couleur** (Gris en premier et par défaut, Bleu, Vert, Rose, Personnalisé). La couleur change toute l'ambiance (fonds, panneaux, cartes, accents). *Personnalisé* construit toute la palette à partir d'une seule couleur (pastilles prêtes à l'emploi + sélecteur libre), ajustée automatiquement pour que le texte reste lisible. On y règle aussi la taille et le format des jaquettes.
- *Jaquettes* : recherche automatique, recherche web, re-télécharger.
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

Les exécutables Windows et Linux sont compilés automatiquement par GitHub Actions :

- à chaque push : onglet **Actions** → dernier build → *Artifacts* ;
- à chaque version officielle (tag `v*`, ex. `v1.0.0`) : une **Release** est publiée sur la page [Releases](https://github.com/NayxYann/PlayNow/releases), avec l'archive Windows (`.zip`) et l'archive Linux (`.tar.gz`).

**Windows** : décompresse `PlayNow-windows-x64.zip` et lance `playnow.exe`. Aucune installation n'est nécessaire.
**Linux** : décompresse `PlayNow-linux-x64.tar.gz` et lance `./playnow`.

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
├── covers.rs      recherche (cache Steam, boutique Steam, DuckDuckGo, Bing) et cache des jaquettes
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
