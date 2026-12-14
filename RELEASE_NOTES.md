## PlayNow 1.0

Première version officielle de PlayNow : un lanceur de jeux simple pour Windows et Linux, inspiré de Playnite.

### Téléchargement

- **Windows** : `PlayNow-windows-x64.zip` → décompresser, lancer `playnow.exe` (aucune installation).
- **Linux** : `PlayNow-linux-x64.tar.gz` → décompresser, lancer `./playnow`.

### Fonctionnalités

**Bibliothèque**
- Tous tes jeux installés au même endroit : Steam, Epic Games, GOG, Riot Games (League of Legends, Teamfight Tactics, VALORANT…), Heroic, Lutris et les instances Minecraft de MultiMC / Prism Launcher.
- Toutes les intégrations sont incluses et activées par défaut, et chacune se désactive d'un interrupteur.
- Trois affichages : grandes jaquettes, petites jaquettes, liste compacte.
- Rangement par source, jeux récents, recherche, tri par nom, dernière partie ou temps de jeu.

**Lancement des jeux**
- Un clic pour jouer. Un bandeau suit la partie : lancement, en cours avec chronomètre, fin.
- Fermeture automatique du launcher après la partie, avec un délai réglable (20 s par défaut) et les boutons « Fermer maintenant » et « Garder ouvert ».
- Le launcher n'est jamais fermé tant qu'un autre de ses jeux est lancé.
- Steam est fermé proprement, avec plusieurs méthodes de repli. Le jeu est aussi repéré via Steam lui-même.
- Programmes associés par jeu, lancés avec lui et fermés à la fin si souhaité.
- Porofessor avec League of Legends et Teamfight Tactics : versions autonome et Overwolf détectées automatiquement.
- Temps de jeu mesuré pour chaque jeu, et journal détaillé de chaque lancement.

**Jaquettes**
- Automatiques, sans clé ni compte : cache du client Steam, images officielles Steam, recherche « nom du jeu cover » comme Playnite (DuckDuckGo, Qwant, Bing), puis Wikipédia.
- Changement manuel : choix parmi les propositions, lien, fichier ou glisser-déposer.
- Formats portrait, paysage et carré.

**Confort**
- Zone de notification (un clic affiche, un autre cache) avec les jeux récents.
- Démarrage avec Windows ou la session, éventuellement caché.
- Paramètres de l'application et Intégrations séparés, comme dans Playnite.
- Thèmes clair, sombre ou système, et couleurs gris (par défaut), bleu, vert, rose ou personnalisée. L'icône de l'application suit le thème.
- Interface moderne et légère : police Inter, icônes Lucide.

### Bon à savoir

- Sous GNOME, l'icône de la zone de notification nécessite l'extension « AppIndicator ».
- En cas de souci (jeu non repéré, jaquette introuvable) : *Paramètres → À propos → Ouvrir le journal*.
- Diagnostic de la détection des jeux : `playnow --scan` dans un terminal.
