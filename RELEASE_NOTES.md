## PlayNow 1.0

Première version officielle de PlayNow : un lanceur de jeux simple pour Windows et Linux, inspiré de Playnite.

### Téléchargement

- **Windows (installeur)** : `PlayNow-Setup-1.0.0.exe` → double-clic, puis Suivant. Pas besoin de droits administrateur ; raccourci dans le menu Démarrer (et sur le bureau si on le coche), désinstallation depuis Paramètres → Applications.
- **Windows (portable)** : `PlayNow-windows-x64.zip` → décompresser, lancer `playnow.exe`.
- **Linux (AppImage)** : `PlayNow-x86_64.AppImage` → `chmod +x PlayNow-x86_64.AppImage`, puis double-clic.
- **Linux (archive)** : `PlayNow-linux-x64.tar.gz` → décompresser, lancer `./playnow`.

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

**Jaquettes et icônes**
- Chaque jeu a une jaquette et son **icône officielle** : celle du launcher, celle extraite de l'exécutable du jeu, ou celle de Steam. Elle est affichée dans la liste et dans le coin des grandes jaquettes.
- Fenêtre « Jaquette et icône » inspirée de Playnite : fichier, lien, retirer, recherche web, automatique.
- Recherche d'images comme Playnite : `"Nom du jeu" cover` sur Bing directement dans PlayNow (résultats de la recherche uniquement), images aux vraies proportions avec leur taille, résolution, transparent, « Charger plus ». Le moteur choisi est retenu et n'est plus remplacé automatiquement.
- **Google Images** : la recherche s'ouvre dans ton navigateur (Google refuse les applications) ; clic droit sur une image → « Copier l'image » ou « Copier l'adresse de l'image », et elle apparaît aussitôt dans PlayNow, prête à être sélectionnée.
- Jaquettes automatiques sans clé ni compte : launcher, cache du client Steam, images officielles Steam, puis recherche web au bon format.
- Formats portrait, paysage et carré.

**Confort**
- Zone de notification (un clic affiche, un autre cache) avec les jeux récents. Au choix, le bouton fermer (×) réduit dans la zone de notification ou quitte PlayNow complètement.
- Icône de l'application redessinée (même gabarit que DualVoice : carré arrondi aux couleurs du thème, symbole blanc), dans la fenêtre, la zone de notification, l'exécutable et l'installeur ; barre du haut et boutons réalignés.
- Démarrage avec Windows ou la session, éventuellement caché.
- Paramètres de l'application et Intégrations séparés, comme dans Playnite.
- Thèmes clair, sombre ou système, et couleurs gris (par défaut), bleu, vert, rose ou personnalisée. L'icône de l'application suit le thème.
- Interface moderne et légère : police Inter, icônes Lucide.

### Bon à savoir

- Sous GNOME, l'icône de la zone de notification nécessite l'extension « AppIndicator ».
- En cas de souci (jeu non repéré, jaquette introuvable) : *Paramètres → À propos → Ouvrir le journal*.
- Diagnostic de la détection des jeux : `playnow --scan` dans un terminal.
