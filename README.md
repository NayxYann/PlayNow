# PlayNow

Un lanceur de jeux **simple** pour Windows et Linux, inspiré de [Playnite](https://github.com/JosefNemec/Playnite), mais réduit à l'essentiel :

- **Une seule bibliothèque** pour tous tes jeux installés (Steam, Epic, GOG, Heroic, Lutris).
- **Un clic sur la jaquette = le jeu démarre**, avec un bandeau qui montre où en est la partie.
- **Le launcher se ferme tout seul** quand tu quittes le jeu, après un délai réglable.
- **Jaquettes automatiques sans configuration** : image officielle Steam, boutique Steam par nom, ou recherche d'images « nom du jeu cover » au bon format.
- **Rangement par source**, temps de jeu, jeux récents.
- **Zone de notification** et **démarrage avec le système**.

Écrit en Rust avec [egui](https://github.com/emilk/egui) : un seul exécutable, léger et rapide.

## Launchers pris en charge

| Launcher | Windows | Linux | Lancement | Fermeture auto |
|---|:-:|:-:|---|---|
| Steam | ✅ | ✅ | `steam://rungameid/…` | fermeture propre (`steam://exit`) |
| Epic Games | ✅ | via Heroic | `com.epicgames.launcher://…` | `EpicGamesLauncher.exe` |
| GOG | ✅ | via Heroic | exécutable du jeu, sans Galaxy | `GalaxyClient.exe` s'il s'est ouvert |
| Heroic (Epic + GOG) | ✅ | ✅ (natif + Flatpak) | `heroic://launch?…` | processus `heroic` |
| Lutris | — | ✅ (natif + Flatpak) | `lutris:rungameid/…` | processus `lutris` |

## Utilisation

- **Clic** sur une jaquette : lance le jeu.
- **Clic droit** : changer la jaquette, relancer la recherche automatique, retirer la jaquette, ouvrir le dossier du jeu, arrêter le suivi.
- **Survol** : temps de jeu et date de la dernière partie.
- **Barre latérale** : *Tous les jeux* (groupés par source), *Récents*, puis une entrée par source.
- **Tri** : nom, dernière partie, temps de jeu.

### Pendant une partie

Un bandeau en haut de la bibliothèque, et un badge sur la jaquette, indiquent l'étape en cours :

| Étape | Affichage | Action possible |
|---|---|---|
| Lancement | « Lancement via Steam… en attente du jeu » + chrono (au-delà de 30 s : « mise à jour possible ») | Arrêter le suivi |
| En cours | point vert + temps de jeu en direct | Arrêter le suivi |
| Fermeture du launcher | compte à rebours + barre de progression | Garder le launcher ouvert |
| Fin | message dans la barre d'état (durée, launcher fermé ou non) | — |

Selon les réglages, PlayNow se **réduit** ou se **cache dans la zone de notification** quand le jeu apparaît, puis **revient** à la fin de la partie. Le temps de jeu de chaque partie est ajouté au total du jeu.

### Jaquettes

Par défaut, aucune clé n'est nécessaire. Ordre de recherche :

1. **Jeu Steam** : image officielle Steam au format choisi.
2. **Boutique Steam par nom** : la plupart des jeux Epic, GOG ou Lutris existent aussi sur Steam, PlayNow récupère alors leur jaquette officielle. En mode automatique, seul un nom identique est accepté, pour ne pas se tromper de jeu.
3. **SteamGridDB** : facultatif, avec une clé gratuite à saisir dans *Intégrations → SteamGridDB*.
4. **Recherche d'images sur Internet** : *« nom du jeu cover »*, filtrée par forme (portrait, paysage, carré). La première image au bon format est appliquée, comme dans Playnite. Ce comportement se désactive dans *Paramètres → Jaquettes*.

Dans la fenêtre « Changer la jaquette », tu peux modifier la recherche, cliquer sur une autre proposition (chaque vignette indique sa source), coller un lien ou un chemin, ou **glisser-déposer** une image. Une jaquette choisie à la main n'est jamais remplacée automatiquement.

## Réglages

Comme dans Playnite, ils sont séparés en deux zones.

**⚙ Paramètres** (l'application) :
- *Général* : démarrer avec Windows ou la session, démarrer caché, icône dans la zone de notification, fermer la fenêtre pour la cacher.
- *Lancement des jeux* : que faire de la fenêtre au lancement (rien, réduire, cacher) et la réafficher à la fin.
- *Apparence* : thème (un seul pour l'instant, la structure est prête pour en ajouter), taille et format des jaquettes.
- *Jaquettes* : recherche automatique, recherche web, re-télécharger.
- *À propos* : version, dossier des données.

**🧩 Intégrations** (un écran par launcher) :
- importer ou non ses jeux ;
- le fermer automatiquement après la partie ;
- **délai avant fermeture en secondes**, 10 s par défaut, pour laisser la synchro cloud se terminer ;
- ne le fermer que s'il n'était pas déjà ouvert avant ;
- plus *SteamGridDB* (clé API).

### Zone de notification sous Linux

PlayNow utilise le protocole *StatusNotifierItem*, sans GTK. Il est pris en charge nativement par KDE, XFCE, Cinnamon et Budgie. Sous **GNOME**, il faut l'extension [AppIndicator](https://extensions.gnome.org/extension/615/appindicator-support/), déjà installée sur Ubuntu et Fedora. Si l'icône ne peut pas être créée, PlayNow le signale dans les paramètres et ne se cache jamais.

Le démarrage automatique crée `~/.config/autostart/playnow.desktop` sous Linux, et une entrée dans `HKCU\…\Run` sous Windows.

## Installation

Les exécutables Windows et Linux sont compilés automatiquement par GitHub Actions :

- à chaque push : onglet **Actions** → dernier build → *Artifacts* ;
- à chaque tag `v*` (ex. `v0.2.0`) : une **Release** est publiée avec les archives.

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

On y trouve `library.json` (bibliothèque, temps de jeu), `settings.json` (réglages) et `covers/` (jaquettes, réduites à 400×600 au maximum).

## Organisation du code

```
src/
├── main.rs        point d'entrée (+ --scan, --autostart)
├── app.rs         interface : bibliothèque, bandeau de partie, Paramètres, Intégrations
├── model.rs       Game, Source, LaunchMethod
├── config.rs      réglages (application + intégrations) et bibliothèque (JSON)
├── runner.rs      lancement, suivi du processus, compte à rebours, fermeture du launcher
├── covers.rs      recherche (Steam, boutique Steam, SteamGridDB, web) et cache des jaquettes
├── textures.rs    chargement des jaquettes en mémoire graphique
├── tray.rs        zone de notification (Windows : tray-icon, Linux : ksni)
├── autostart.rs   démarrage avec le système
├── icon.rs        icône de l'application, dessinée par le code
└── scan/          un fichier par launcher (+ lecteur VDF de Valve)
```

Pour ajouter un launcher : un fichier dans `scan/` qui renvoie des `Game`, une entrée dans `Source`, et il apparaît automatiquement dans les Intégrations.

## Tests

```bash
cargo test                 # tests rapides
cargo test -- --ignored    # simule des parties + la fermeture d'un faux launcher (Linux, ~15 s)
```
