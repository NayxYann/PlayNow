## PlayNow 2.0 bêta 3

### Epic Games : nouveau launcher

- Prise en charge du **nouveau launcher Epic** (2026), qui range ses données dans `AppData\Local\com.epicgames.eglv2` au lieu de `C:\ProgramData\Epic` : les jeux Epic installés avec lui n'étaient pas détectés du tout.
- Jeux installés : nom, dossier, icône de l'exécutable et jaquette officielle.
- Jeux possédés non installés : bibliothèque du compte connecté au launcher (les extensions sont écartées).
- L'ancien launcher Epic reste pris en charge.
- Icône de l'intégration Epic trouvée aussi avec le nouveau launcher.

### SteamGridDB : icônes

- Nouvelle option **« Remplacer aussi toutes les icônes par celles de SteamGridDB »** (Paramètres → Apparence), en plus des jaquettes : l'icône la plus populaire de chaque jeu, pour les intégrations choisies. Décocher remet les icônes d'avant, y compris celles choisies à la main.

### Bibliothèque

- Interrupteur **« Non installés »** dans la barre de gauche (avec le nombre de jeux) pour afficher ou cacher les jeux possédés non installés.

## PlayNow 2.0 bêta 2

Corrections après un tour complet des intégrations et de l'application.

### Battle.net

- L'application Battle.net n'apparaît plus comme un jeu.
- Si Battle.net est fermé, PlayNow l'ouvre d'abord, attend qu'il soit prêt, puis demande le jeu (avant, il ouvrait parfois seulement la page du jeu).
- Commande de lancement transmise exactement comme Battle.net l'attend (`--exec="launch …"`).
- Codes de lancement ajoutés : Call of Duty: Modern Warfare 2 Campaign Remastered, Blizzard Arcade Collection.

### Intégrations

- Heroic : jeux Amazon installés et programmes ajoutés à la main dans Heroic détectés.
- Steam : outils écartés (anciens Proton, Steamworks SDK, serveurs dédiés, bandes-son).

### Sécurité et blocages

- Un launcher n'est plus fermé à la fin d'une partie si un autre de ses jeux tourne encore, même lancé en dehors de PlayNow (avant, fermer Steam pouvait couper l'autre jeu).
- Lutris et PowerShell (Xbox) ne peuvent plus bloquer la recherche des jeux : abandon au bout de 30 s / 60 s.
- Recherche des jeux interrompue par une erreur : message clair, bibliothèque inchangée, bouton Actualiser débloqué.
- Suivi d'une partie qui plante : la partie se termine proprement au lieu de rester « en cours ».
- Recherche de jaquette qui plante : les autres continuent (plus de jaquettes « en recherche » pour toujours).
- Réglages ou bibliothèque illisibles : copie de sauvegarde gardée avant d'être remplacés (l'historique de jeu n'est plus perdu).
- Vérification SteamGridDB interrompue : message au lieu d'une attente sans fin.
- itch.io : une minute au plus pour lister les jeux possédés.

### Divers

- Boutons « Ouvrir le dossier » et « Ouvrir le journal » avec les icônes de l'application ; texte de la page Jaquettes à jour (SteamGridDB).

## PlayNow 2.0 bêta 1

Pré-version pour tester les **jeux possédés non installés**. Elle n'est pas proposée comme mise à jour normale.

### Jeux possédés non installés

- Nouvelle option dans chaque intégration compatible : **« Afficher aussi les jeux possédés mais pas installés »** (désactivée par défaut).
- Sources, toutes officielles ou locales, sans se connecter à la place d'un launcher :
  - **Steam** : API Web de Steam avec ta clé (gratuite, bouton « Créer ma clé »), pour le compte connecté à Steam sur l'ordinateur ;
  - **GOG** : base locale de GOG Galaxy ;
  - **Epic** : catalogue en cache du launcher Epic ;
  - **itch.io** : application itch, ou clé d'API itch.io ;
  - **Heroic** : bibliothèques Epic, GOG et Amazon en cache ;
  - **Lutris** : bibliothèque Lutris ;
  - **Riot** : les jeux Riot, avec le client Riot.
- EA, Ubisoft, Battle.net et Xbox restent limités aux jeux installés : pas de voie officielle pour lister les jeux possédés.
- Les jeux non installés sont **grisés** avec une pastille. Un clic (ou « Installer avec… » au clic droit) ouvre le launcher pour les installer ; ils deviennent jouables au prochain « Actualiser ».
- Bouton **Installés / Tous** dans la barre du haut pour cacher les jeux non installés.
- Pas de doublon : un jeu déjà installé (même sous une autre source) n'apparaît pas en non installé.

### Divers

- La barre de recherche s'adapte à la largeur de la fenêtre.

## PlayNow 1.3.5

### Masquer des jeux

- **Clic droit → « Masquer »** sur un jeu : il disparaît de la bibliothèque, de la recherche, des compteurs et des jeux récents de la zone de notification, sans être désinstallé.
- Les jeux masqués se retrouvent dans **« Masqués »** (barre de gauche, visible dès qu'un jeu est masqué) : clic droit → « Afficher à nouveau ».
- Liste aussi dans **Paramètres → Jeux → Jeux masqués**, avec un bouton « Afficher » par jeu et « Tout afficher ».
- La page « Lancement des jeux » des paramètres s'appelle maintenant « Jeux ».

## PlayNow 1.3.4

### Thème violet

- Nouveau thème **Violet**, à la couleur du logo, appliqué **par défaut** à la place du gris (y compris pour ceux qui étaient restés sur le gris par défaut).
- Ordre dans Apparence : Violet, Bleu, Vert, Rose, Gris, Personnalisé.

### Icônes des intégrations

- **Epic Games** et **Heroic** : l'icône est cherchée dans tous les emplacements connus, au lieu d'abandonner au premier programme dont l'icône ne se lit pas.
- Lecture des icônes d'exécutable plus tolérante (images lues une à une si l'icône complète est refusée).
- Heroic reconnu dans « Ajouter ou supprimer des programmes » même quand son nom contient sa version (« Heroic 2.x »).
- Sans icône locale ni icône nette sur le site officiel, une icône plus petite est utilisée plutôt qu'aucune.

### Actualiser

- L'icône du bouton tourne exactement autour de son centre.

## PlayNow 1.3.3

### Nouveau logo

- Une **manette** blanche remplace le ▶ : même gabarit qu'avant (carré arrondi, couleur unie).
- Icône de base (exécutable, installeur, raccourci épinglé) **violette** ; partout ailleurs, la couleur du thème, **barre des tâches comprise**, mise à jour dès qu'on change de thème.

### SteamGridDB

- Option **« Remplacer toutes les jaquettes par celles de SteamGridDB »** (la plus populaire de chaque jeu) ; la décocher remet les jaquettes d'avant, y compris celles choisies à la main.
- Choix des **intégrations** qui reçoivent des jaquettes SteamGridDB (par exemple Riot oui, Steam non).
- Les icônes ne sont jamais prises sur SteamGridDB automatiquement.

### Interface

- Le bouton **Actualiser** tourne pendant la relecture des launchers.
- Icônes des intégrations plus propres : la plus grande icône déclarée par le site officiel (comme les raccourcis d'un navigateur), coins arrondis pour les icônes carrées pleines, plaque claire sous les icônes sombres.

### Téléchargement

- **Windows** : `PlayNow-Setup-1.3.3.exe` → double-clic, puis Suivant. Il met à jour une installation existante (PlayNow est fermé automatiquement) ; tes jeux et réglages sont conservés.
- **Linux (AppImage)** : `PlayNow-x86_64.AppImage` → `chmod +x PlayNow-x86_64.AppImage`, puis double-clic.
- **Linux (archive)** : `PlayNow-linux-x64.tar.gz` → décompresser, lancer `./playnow`.

---

## PlayNow 1.3.2

### SteamGridDB

- Nouveau dans **Paramètres → Apparence** : un bouton pour se connecter à SteamGridDB (compte Steam) et créer sa clé gratuite, un bouton pour la coller, et la vérification de la clé.
- Avec une clé, les jeux sans jaquette ou icône officielle (Riot, Battle.net, jeux ajoutés à la main…) en reçoivent une de SteamGridDB ; les jaquettes composées sont remplacées.
- Dans **Jaquette et icône**, un bouton **SteamGridDB** affiche les images du jeu : un clic pour en choisir une.

### Plus agréable à utiliser

- Les fenêtres **Jaquette et icône**, **SteamGridDB** et **Programmes associés** se ferment en cliquant en dehors ou avec Échap ; Échap ferme aussi « Ajouter un jeu ».
- **Ctrl+F** pour chercher un jeu, **Échap** pour effacer la recherche, **Entrée** lance le jeu s'il est le seul trouvé ; **F5** relit les launchers.

### Icônes des launchers

- Plus nettes : icône « écran d'accueil » des sites officiels (180 px) en priorité, et icône installée trop petite remplacée.
- Toujours visibles : une icône sombre sur fond transparent est posée sur une plaque claire ; marges vides retirées.

---

## PlayNow 1.3.1

- **Icônes de tous les launchers** : aussi trouvées via « Ajouter ou supprimer des programmes » de Windows ; pour un launcher non installé, l'icône de son site officiel (gardée en cache). Elles s'affichent aussi sur la page d'accueil du premier démarrage.
- **Jaquettes des jeux hors Steam** :
  - Epic : jaquette officielle du catalogue en cache du launcher ;
  - Heroic (Epic et GOG) : jaquette de la bibliothèque Heroic ;
  - GOG : jaquette officielle de l'API GOG ;
  - Xbox : affiche officielle de la boutique Microsoft ;
  - sans jaquette officielle (Riot Games, jeux ajoutés à la main…) : une jaquette composée avec l'icône du jeu sur un fond aux couleurs du launcher, au lieu d'une carte vide.
- **La croix réduit dans la zone de notification** par défaut (réglage dans Paramètres → Général).

---

## PlayNow 1.3

### Nouveautés

- **Page d'accueil au premier démarrage** : les jeux trouvés launcher par launcher, et un interrupteur pour choisir les intégrations à activer.
- **Vraies icônes des launchers** dans Intégrations et dans la barre latérale : celles des programmes installés sur ton ordinateur (Steam, Epic, Battle.net…). Un launcher absent garde sa vignette de couleur.
- **Désinstallation complète** : la désinstallation propose aussi d'effacer la bibliothèque, les jaquettes, les réglages et le journal.

### Corrections

- **Mise à jour avec PlayNow ouvert** : l'installeur arrête PlayNow complètement, même caché dans la zone de notification.
- **Epic Games** : manifestes lus plus tolérants (marque BOM, catégories vides), jeux listés par le launcher sans manifeste repris en secours, détails dans le journal.

### Plus léger

- Images gardées en mémoire à la taille d'affichage (et non plus en pleine résolution), libérées quand la fenêtre est cachée ou réduite.
- Aucun rafraîchissement de l'interface quand la fenêtre n'est pas visible ; aucune activité au repos.
- Chargeurs d'images inutilisés retirés, exécutable optimisé (LTO).

---

## PlayNow 1.2

### Nouvelles intégrations

- **Battle.net** : jeux Blizzard et Activision (Overwatch, Diablo, World of Warcraft, Hearthstone, Call of Duty…), lancés par Battle.net.
- **EA app** (ex-Origin), **Ubisoft Connect**, **Xbox / Microsoft Store** (jeux PC Xbox et Game Pass) et **Rockstar Games Launcher** (Windows).
- **itch.io** (Windows et Linux) et **Bottles** (Linux).
- **Jeux ajoutés à la main** : n'importe quel programme, script ou émulateur (avec arguments). Bouton *Ajouter un jeu* dans la bibliothèque, ou glisser un programme dessus ; clic droit pour le modifier ou le retirer.

### Intégrations plus lisibles

- Chaque intégration a sa vignette de couleur ; cartes plus compactes et résumé (intégrations actives, nombre de jeux).
- Les intégrations sans jeux ou désactivées n'encombrent plus la barre latérale de la bibliothèque.

---

## PlayNow 1.1

### Nouveautés

- **Ordre des intégrations** : dans l'onglet Intégrations, glisse une carte vers le haut ou le bas pour changer l'ordre des sources ; la bibliothèque (barre latérale et rangement des jeux) suit cet ordre.
- **Démarrer caché dans la zone de notification** fonctionne enfin : au démarrage de la session, PlayNow reste dans la zone de notification au lieu d'ouvrir sa fenêtre (la fenêtre était réaffichée de force après sa première image).

---

## PlayNow 1.0

Première version officielle de PlayNow : un lanceur de jeux simple pour Windows et Linux, inspiré de Playnite.

### Téléchargement

- **Windows (installeur)** : `PlayNow-Setup-1.1.0.exe` → double-clic, puis Suivant. Pas besoin de droits administrateur ; raccourci dans le menu Démarrer (et sur le bureau si on le coche), désinstallation depuis Paramètres → Applications.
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
- Fenêtre « Jaquette et icône » : pour chaque image, **Fichier…**, **Coller** (image ou lien copié), **lien d'une image**, **Automatique**, **Retirer**, glisser-déposer, et un bouton qui ouvre `"Nom du jeu" cover` sur **Google Images** dans le navigateur.
- Jaquettes et icônes automatiques sans clé ni compte, uniquement des images officielles : launcher, icône de l'exécutable du jeu, cache du client Steam, images officielles Steam.
- Formats portrait, paysage et carré.

**Confort**
- Zone de notification (un clic affiche, un autre cache) avec les jeux récents. Au choix, le bouton fermer (×) réduit dans la zone de notification ou quitte PlayNow complètement.
- Icône de l'application redessinée (même gabarit que DualVoice : carré arrondi, symbole blanc) : bleu de DualVoice pour l'exécutable et l'installeur, couleur du thème dans la fenêtre, la barre des tâches et la zone de notification ; barre du haut et boutons réalignés.
- Démarrage avec Windows ou la session, éventuellement caché.
- Paramètres de l'application et Intégrations séparés, comme dans Playnite.
- Thèmes clair, sombre ou système, et couleurs gris (par défaut), bleu, vert, rose ou personnalisée. L'icône de l'application suit le thème.
- Interface moderne et légère : police Inter, icônes Lucide.

### Bon à savoir

- Sous GNOME, l'icône de la zone de notification nécessite l'extension « AppIndicator ».
- En cas de souci (jeu non repéré, jaquette introuvable) : *Paramètres → À propos → Ouvrir le journal*.
- Diagnostic de la détection des jeux : `playnow --scan` dans un terminal.
