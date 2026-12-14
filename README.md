# PlayNow

Un lanceur de jeux **simple** pour Windows et Linux, inspiré de [Playnite](https://github.com/JosefNemec/Playnite), mais réduit à l'essentiel :

- **Une seule bibliothèque** pour tous tes jeux installés (Steam, Epic, GOG, Heroic, Lutris).
- **Un clic sur la jaquette = le jeu démarre.**
- **Le launcher se ferme tout seul** quand tu quittes le jeu (réglable launcher par launcher).
- **Jaquettes automatiques** : recherche par nom du jeu et par format d'image, la première trouvée est appliquée. Tu peux en choisir une autre à tout moment.
- **Rangement par source** : un onglet par launcher, et une vue « Tous les jeux » groupée par source.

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
- **Clic droit** : changer la jaquette, relancer la recherche automatique, retirer la jaquette, ouvrir le dossier du jeu.
- **Barre latérale** : *Tous les jeux*, *Récents*, puis une entrée par source.
- **⟳ Actualiser** : relit les launchers (nouveaux jeux installés, jeux désinstallés).
- **Taille** : agrandit ou réduit les jaquettes.

### Jaquettes

1. Pour un jeu **Steam**, PlayNow prend l'image officielle de Steam au format choisi. Aucune configuration n'est nécessaire.
2. Pour les autres jeux, PlayNow cherche *« nom du jeu »* sur [SteamGridDB](https://www.steamgriddb.com) en filtrant les dimensions du format choisi, et applique la **première** image trouvée.
   Il faut une **clé API gratuite** : [steamgriddb.com → Préférences → API](https://www.steamgriddb.com/profile/preferences/api), à coller dans ⚙ Réglages.
3. Dans la fenêtre « Changer la jaquette », tu peux modifier le texte de recherche, cliquer sur une autre proposition, coller un lien ou un chemin d'image, ou **glisser-déposer** un fichier.

Formats disponibles : **Portrait** (600×900, comme une boîte de jeu), **Paysage** (920×430), **Carré** (1024×1024). Les cartes prennent la forme du format choisi.

Une jaquette que tu as choisie toi-même n'est jamais remplacée par la recherche automatique.

### Fermeture automatique du launcher

Après le lancement, PlayNow repère le processus du jeu grâce à son **dossier d'installation** : exécutable, dossier de travail ou ligne de commande, ce qui marche aussi avec Wine et Proton. Quand ce processus disparaît, PlayNow attend 5 secondes (le temps de la synchronisation cloud) puis ferme le launcher.

Par défaut, le launcher n'est fermé **que si c'est PlayNow qui l'a ouvert** : si Steam était déjà ouvert avant, on n'y touche pas. Tout se règle dans ⚙ Réglages.

## Installation

Les exécutables Windows et Linux sont compilés automatiquement par GitHub Actions :

- à chaque push : onglet **Actions** → dernier build → *Artifacts* ;
- à chaque tag `v*` (ex. `v0.1.0`) : une **Release** est publiée avec les archives.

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

On y trouve `library.json` (bibliothèque), `settings.json` (réglages) et `covers/` (jaquettes, réduites à 400×600 au maximum).

## Organisation du code

```
src/
├── main.rs        point d'entrée (+ option --scan)
├── app.rs         interface egui
├── model.rs       Game, Source, LaunchMethod
├── config.rs      réglages et bibliothèque (JSON)
├── runner.rs      lancement, suivi du processus, fermeture du launcher
├── covers.rs      recherche et cache des jaquettes
└── scan/
    ├── steam.rs   libraryfolders.vdf + appmanifest_*.acf
    ├── epic.rs    manifestes *.item (Windows)
    ├── gog.rs     registre Windows
    ├── heroic.rs  installed.json de Legendary / GOG
    ├── lutris.rs  lutris --list-games --json
    └── vdf.rs     lecteur du format KeyValues de Valve
```

Pour ajouter un launcher : un fichier dans `scan/` qui renvoie des `Game`, une entrée dans `Source`, et c'est tout.

## Tests

```bash
cargo test                 # tests rapides
cargo test -- --ignored    # simule une partie + la fermeture d'un faux launcher (Linux, ~15 s)
```
