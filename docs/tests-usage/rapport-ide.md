# Test d'usage : l'IDE intégré (`vxs ide`) et l'extension VS Code

*VXS 1.0.0-beta.3, compilé avec `cargo build --release`. Test du 22/12/2026.*

**Personnage** : un utilisateur Windows curieux. Un ami lui a dit « installe VXS
et appuie sur F5 ». Il ne connaît ni bash, ni Rust, ni VXS. Il apprend avec
l'aide F1, `help` dans la console, le README et `INSTALL_WINDOWS.md`, jamais
avec le code source.

**Conditions** : je n'avais pas de Windows. L'IDE a tourné sous Linux dans un
vrai pseudo-terminal (`pty` Python) et l'écran a été relu avec `pyte`. Le HOME
était jetable et rempli de faux fichiers (`Photos/IMG_000x.jpg`, `sauvegarde.zip`,
`video_vacances.mp4`, `notes.txt`…). J'ai essayé trois tailles de fenêtre :
110×34, **120×30** (fenêtre par défaut de la console Windows) et 80×24.
L'installateur a été évalué sur `installer/vxs.iss`, le README et
`INSTALL_WINDOWS.md`. L'extension VS Code a été évaluée sur son README, sa grammaire
(tokenisée avec `vscode-textmate` sur tous les `examples/*.vxs`), ses extraits
(développés puis passés à `vxs check`) et ses commandes (`package.json`,
`extension.js`). VS Code lui-même n'a pas été lancé.

Les captures sont brutes. Le HOME jetable avait un chemin long
(`/tmp/claude-0/s/…/scratchpad/home`, 45 caractères), ce qui accentue les
coupures à droite : voir G3, revérifié avec un HOME court. Les lignes vides de
la console sont retirées, sauf dans la capture 9. Toutes les captures sont dans
[`captures-ide/`](captures-ide/).

---

## 1. Résumé

L'IDE fait une **très bonne première impression technique**. Il s'ouvre sur une
démo commentée, F5 marche du premier coup, et la sortie est un vrai tableau
trié. Les erreurs sont en français et pointent la colonne exacte, souvent avec un
« vouliez-vous dire ». La vérification en direct met un ● dans la marge avant
même l'exécution. F6 (simulation), Échap (arrêt), Ctrl-Z, la protection de
Ctrl-Q, la molette et le clic marchent. Écrire de zéro un script qui renomme des
photos par date m'a pris environ 10 minutes avec `help` seulement. Le résultat
était juste, simulé d'abord avec F6, puis annulable avec `vxs undo`.

Il y a quand même **trois frictions qui gâchent le « waouh » des cinq premières minutes** :

1. **La console est trop petite pour la démo.** À 120×30, elle montre 7 lignes,
   et la démo en produit environ 25. Le moment fort, « Bloqué comme prévu », est
   à trois pages plus bas, et il est coupé à droite dès que le chemin est long
   ou la fenêtre étroite.
2. **Sous Windows, la démo risque d'afficher un tableau vide.** Elle liste les
   fichiers à la racine du profil (`C:\Users\Ana`), où il n'y a en général que
   des dossiers. Reproduit avec un profil qui ne contient que des dossiers : rien
   sous le titre, puis « Taille totale : 0 ».
3. **F8 sur la démo autorise le « piratage ».** F7 classe en *erreur* l'écriture
   refusée que la démo veut justement montrer, et F8 propose
   `write ~/vxs-test.txt`. Le script de la démo invite lui-même à faire F7 puis
   F8. Après F8 et F5, le fichier `vxs-test.txt` est bel et bien écrit.

L'extension VS Code est simple et propre : coloration correcte sur tous les
exemples, vérification à l'enregistrement, correction rapide pour `needs`. Mais
**l'extrait `try` produit du code qui ne marche pas** (`catch {` sans nom, puis
`$err`), et le guide Windows ne parle pas de l'installateur.

**Score : 6,5 / 10.** La base est solide. La plupart des frictions se règlent
avec peu de travail.

---

## 2. Points classés par gravité

Chaque point indique la touche ou l'action, le résultat, ce que j'attendais et une suggestion.

### Bloquant

Aucun point n'empêche d'avancer. Le point G1 peut en devenir un sous Windows,
voir plus bas.

### Gênant

| # | Action | Résultat | Attendu | Suggestion |
|---|--------|----------|---------|------------|
| G1 | F5 sur la démo, avec un profil qui ne contient que des dossiers (cas courant de `C:\Users\…`) | Rien sous « Les 5 plus gros fichiers… », puis `Taille totale : 0, dont 0 fichier(s)` (capture 9). Non vérifié sur un vrai Windows : `NTUSER.DAT` et ses voisins sont cachés ou système, et je ne sais pas si `ls` les montre. S'il les montre, c'est encore pire | Un tableau parlant dès le premier F5 | Faire analyser `~/Downloads` ou `~/Documents` à la démo, avec repli sur `~`. Afficher « (aucun fichier) » pour un tableau vide. `sum` d'une liste vide de tailles devrait donner `0 B` |
| G2 | F5 sur la démo à 120×30 | La console fait 7 lignes et la sortie environ 25. Il faut trois PgSuiv pour voir la fin et « Bloqué comme prévu » (captures 3 à 5) | Voir le résultat sans défiler, ou pouvoir agrandir la console | Agrandir la console pendant l'exécution, ou permettre de la redimensionner (Ctrl-↑/↓, ou glisser la bordure), ou une touche « console plein écran ». La démo pourrait aussi être plus courte |
| G3 | Lire une ligne longue dans la console (message de refus, `[DRY] mv …` de F6) | La ligne est coupée au bord, sans retour à la ligne ni défilement horizontal. Avec mon HOME long, c'était déjà le cas à 120 colonnes : `(ajoutez \`write …` disparaît, et la **destination** du `mv` simulé est invisible (capture 8). Revérifié avec un HOME court (`/tmp/ana`, de la longueur de `C:\Users\Ana`) : ça passe à 120 colonnes, mais c'est coupé à 80 (`(ajoutez \`wr`). Un profil OneDrive (`C:\Users\Ana\OneDrive\Documents\…`) ou un nom de dossier long coupera même à 120 | Voir toute la ligne | Faire revenir à la ligne les sorties de texte. Pour F6, la destination est l'information essentielle |
| G4 | F7 puis F8 sur la démo d'origine | F7 : `ligne 45:24 erreur sera refusé`. F8 insère `write ~/vxs-test.txt`, et F5 écrit alors le fichier « piratage » (capture 6) | La démo dit que ce refus est *voulu* et attrapé par `try` | Dans un `try`, classer ce diagnostic en *info* (« sera refusé, et attrapé par try »). Ne pas mettre dans le `needs` proposé les écritures protégées par `try`. Ou changer la consigne de la démo (« supprimez le bloc needs, puis F7 ») |
| G5 | F1 (aide), à toutes les largeurs testées (80, 110, 120) | La boîte d'aide a une largeur fixe et le texte est coupé : `F6 simuler : rien n'est`, `F8 insérer le bloc need`, `Ctrl-Z / Ctrl-Y annuler` (« rétablir » manque), `commandes précédent` (capture 2) | Une aide lisible en entier | Élargir la boîte ou mettre l'aide sur une seule colonne |
| G6 | `print $total` dans la console après F5 | `variable $total inconnue`. C'est écrit dans l'aide F1, mais l'IDE se présente « à la manière de PowerShell ISE », où les variables du script restent disponibles | Pouvoir inspecter les variables après F5 | Garder la portée du dernier F5 pour la console, ou au moins le proposer, comme dans ISE |
| G7 | Ctrl-C / Ctrl-V, Maj+flèches, Ctrl-F dans l'éditeur | Il ne se passe rien. Pas de sélection, pas de copier-coller interne, pas de recherche | Les raccourcis de base de Windows | Au minimum Ctrl-F (chercher). Sinon, l'écrire dans F1 (« sélection : pas encore ; collez avec clic droit ») |
| G8 | Coller un bloc de plusieurs lignes (clic droit dans le terminal) | Le collage brut subit l'indentation automatique : le corps de la boucle est indenté deux fois et `}` est décalé. Le collage entre crochets (bracketed paste) n'est pas activé : `?2004h` n'est jamais envoyé | Un bloc collé tel quel | Activer le collage entre crochets et désactiver l'indentation automatique pendant un collage |
| G9 | Tab dans la console (`ls ~/Ph` puis Tab, `where .s` puis Tab) | Rien. Le README vante la complétion du REPL | La même complétion que dans le REPL | Brancher la complétion du REPL sur la console |
| G10 | Changer le dossier analysé par la démo | `ls ~` est écrit **deux fois** (lignes 15 et 23). Après la modification de la ligne 15, « Taille totale » porte toujours sur `~`, et la moyenne ajoutée est fausse sans qu'on s'en aperçoive (capture 7) | Un seul endroit à changer | Commencer la démo par `let dossier = ~`, avec le commentaire « changez-moi » |
| G11 | `INSTALL_WINDOWS.md`, le guide Windows dédié | Il demande un compte GitHub et une branche ancienne (`claude/beautiful-wright-68os43`), puis copie et PATH à la main dans PowerShell. **Il ne parle pas de `VXS-Setup.exe`**, qui n'apparaît qu'en bas du README | « Téléchargez VXS-Setup.exe, double-cliquez » en premier | Mettre l'installateur en tête du guide (lien vers la page Releases) et garder la méthode manuelle comme variante |
| G12 | Extrait `try` dans VS Code | Il produit `} catch {` puis `print "erreur : $err.message"`. `vxs check` répond `variable $err inconnue`, et l'exécution échoue | Un extrait qui marche tel quel | Écrire `} catch err {` dans l'extrait |
| G13 | Ctrl-Q quand le curseur est sur une ligne qui a un diagnostic | Le message « modifications non enregistrées : Ctrl-Q à nouveau… » est masqué par le diagnostic de la ligne. Le second Ctrl-Q quitte sans enregistrer | Voir l'avertissement avant de perdre son travail | Donner la priorité au message de Ctrl-Q, ou demander une confirmation (o/N) |
| G14 | `if ls ~ -> length > 3 { … }` (une erreur de débutant typique) | `mot nu ls inattendu… écrivez "ls" pour du texte ou $ls pour une variable` | « mettez la commande entre parenthèses : `(ls ~ -> length)` » | Proposer les parenthèses quand le mot nu est une commande connue |
| G15 | Erreur de syntaxe : `{` jamais fermé à la ligne 1 | `} manquant pour fermer le bloc --> syn.vxs:5:1`, avec un extrait vide (capture 10) | Montrer la ligne 1 où le bloc s'ouvre | « bloc ouvert ligne 1 (`if 3 > 2 {`) jamais fermé » |

### Détail

| # | Action | Résultat | Suggestion |
|---|--------|----------|------------|
| D1 | `vxs ide chemin/qui/n/existe/pas.vxs` (une faute dans le chemin) | L'éditeur s'ouvre, vide, sans signaler que le fichier n'existe pas. F5 affiche alors « enregistrez d'abord le script (nom de fichier ci-dessous) », sans champ de saisie visible | Afficher « nouveau fichier » dans la barre de titre ou d'état |
| D2 | `vxs ide` sans fichier, puis taper | La première ligne `# Nouveau script VXS — F1 pour l'aide` est du vrai texte, et le curseur est placé devant : on obtient `print 1# Nouveau script…` (capture 11) | Placer le curseur à la ligne 3, ou faire de cette ligne un texte indicatif qui disparaît à la frappe |
| D3 | Échap dans la console après ↑ | La ligne rappelée reste, et la commande suivante est collée derrière (`ls ~ -> first 3help`) | Échap vide la ligne, comme dans PowerShell |
| D4 | Marge et barre d'état | La marge met ● (erreur) mais la barre d'état dit ⚠ pour le même problème. Le marqueur `i` (info) n'est pas expliqué dans F1 | Harmoniser les symboles et ajouter `i` à l'aide |
| D5 | Barre d'état à 80 colonnes | « Ctrl-Q quitter » est coupé, et les messages longs recouvrent `L1 C1` | Raccourcir le texte (« F5 ▶ · F6 simul. · F1 aide · ^Q quitter ») |
| D6 | Messages d'erreur | Il reste de l'anglais : `No such file or directory (os error 2)`, `opération Add impossible entre size et int`, `expected value at line 1 column 1`. `ls ~/Photo` ne suggère pas `~/Photos`. `division par zéro` est classée « erreur de type » | Traduire, et proposer « écrivez 5mb » pour `3mb + 5` |
| D7 | Erreur dans la console | Elle affiche `--> <-c>:1:7` | `--> console:1:7` |
| D8 | `help` dans la console | Environ 70 lignes dans une console de 7 lignes. Le sujet `modules` apparaît deux fois dans « Sujets » | Ouvrir l'aide dans la vue défilante, ou par catégories |
| D9 | Pas de `undo` dans l'IDE | Après un F5 qui renomme des fichiers, il faut aller dans un autre terminal et taper `vxs undo`. `undo` et `!vxs undo` échouent dans la console (le second parce que `vxs` n'était pas dans le PATH de mon environnement) | Une commande `undo` dans la console, ou une touche |
| D10 | Indentation automatique | Une ligne `-> …` qui suit `ls ~/Photos` n'est pas indentée, alors que la démo indente les pipelines | Indenter après une ligne terminée par une commande suivie de `->` |
| D11 | F8 quand il n'y a pas de bloc `needs` | Le bloc est inséré entre un commentaire et le code qu'il commente (`# 2. ls renvoie…` puis `needs { … }`) | L'insérer avant le premier commentaire de section, ou juste après l'en-tête |
| D12 | Couleurs | Les nombres sont en bleu pur (`#0000ee`), peu lisibles sur un fond noir de console Windows | Un bleu plus clair |
| D13 | Grammaire VS Code | `date 2026-12-01` : seul `2026` est coloré. `open` et `secret` placés après `let x =` ne sont pas colorés comme des commandes. `read` sur la même ligne que `needs {` n'est pas reconnu. `catch err` et `--force` dans `def` ne sont pas colorés | Ajouter des motifs date, commande après `=` et `needs` sur une ligne |
| D14 | Extension VS Code | « VXS : vérifier » ne dit rien quand le script n'a aucun problème. Sous Windows, la commande envoyée au terminal (`& "vxs" "fichier"`) est de la syntaxe PowerShell et échoue si le terminal par défaut est `cmd.exe`. Le chemin entre `"…"` serait interpolé par PowerShell s'il contenait `$`. L'extension est en version 0.9.0, VXS en 1.0.0-beta.3. Le README de l'extension ne cite pas les extraits `main` et `use` | Afficher « aucun problème », utiliser `ProcessExecution` ou détecter le shell, aligner les versions |
| D15 | `vxs check` sur un fragment `-> where …` (extraits `each` et `where` seuls) | `trouvé \`\|\`` alors que le texte contient `->` | Nommer le jeton tel qu'il est écrit |
| D16 | Installateur | F5 enregistre la démo par-dessus `Documents\VXS\demo.vxs`, et `onlyifdoesntexist` empêche une réinstallation de la remettre. Une copie existe dans `exemples\`, mais rien ne le dit | Le dire dans la démo (« original : exemples\demo.vxs ») |

### Ce qui marche bien (à garder)

- La démo d'ouverture est commentée, en français, avec un « à vous ! » à la fin.
- **La vérification en direct** : ● dans la marge et message dans la barre
  d'état pendant la frappe (variable inconnue, commande introuvable avec
  « vouliez-vous dire `print` ? »).
- **Les erreurs à l'exécution** : fichier, ligne, colonne, extrait souligné
  (`^^^^`) et suggestions (`$totl` → `$total`, `prnit` → `print`, champ absent
  avec la liste des champs, `let mut` proposé). C'est au niveau de Rust ou d'Elm.
- **F6** : la simulation `[DRY] mv …` donne confiance avant de renommer de vraies photos.
- **Échap** arrête une exécution longue (`── arrêté ──`), et l'éditeur reste utilisable pendant qu'un script tourne.
- **Ctrl-Z annule F8 d'un coup.** Ctrl-Q protège les modifications non enregistrées (sauf G13).
- Le clic et la molette marchent. Les lignes longues de l'éditeur défilent horizontalement. L'historique ↑ ↓ de la console marche.
- `vxs undo` remet bien les quatre photos renommées.
- L'installateur sans droits administrateur ouvre l'éditeur sur la démo à la fin, et l'ajout au PATH est optionnel et retiré proprement. La CI l'installe en mode silencieux pour le tester.

---

## 3. Déroulé et captures

### 3.1 Ouverture (110×34)

Capture 1. Ce qu'on voit en premier : la démo, la console, la barre de raccourcis.

```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
 18       -> first 5
 19       -> select .name .size .modified
┌ Console ───────────────────────────────────────────────────────────────────────────────────────────────────┐
│Console VXS : tapez une commande puis Entrée (ex. ls . -> first 3).                                         │
│F5 exécute le script du haut ; sa sortie s'affiche ici.                                                     │
│VXS ❯                                                                                                       │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 F5 exécuter · F6 simuler · F2 console/éditeur · F1 aide · Ctrl-S enregistrer · Ctrl-Q quitter          L1 C1
```


### 3.2 F1 : l'aide, coupée à droite (G5)

Capture 2. Les colonnes de droite sont tronquées : « rien n'est », « bloc need »,
« annuler » (sans « rétablir »), « commandes précédent ».

```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…┌ Aide — VXS ──────────────────────────────────────────────────────────────┐
  6              │Script (en haut)                                                          │
  7   # 1. Les dr│  F5            exécuter (enregistre d'abord)    F6  simuler : rien n'est │
  8   #    Ni écr│  F7            vérifier                          F8  insérer le bloc need│
  9   needs {    │  Ctrl-S        enregistrer                       Ctrl-Z / Ctrl-Y  annuler│
 10       read  ~│  Échap         arrêter l'exécution               Tab  indenter           │
 11   }          │                                                                          │
 12              │Console (en bas)                                                          │
 13   # 2. ls ren│  Entrée        exécuter la commande tapée        ↑ ↓  commandes précédent│
 14   print "Les │  PgPréc/PgSuiv faire défiler                     clear  vider la console │
 15   ls ~       │  Chaque commande s'exécute à part : une variable du script n'y existe pas│
 16       -> wher│                                                                          │
 17       -> sort│Partout                                                                   │
 18       -> firs│  F2 ou clic    passer de l'éditeur à la console  molette  faire défiler  │
 19       -> sele│  F1            cette aide                        Ctrl-Q  quitter         │
┌ Console ───────│                                                                          │────────────────┐
│Console VXS : ta│Marge : ● erreur  ▲ attention ; le message s'affiche dans la barre d'état.│                │
│F5 exécute le sc│Aide du langage : tapez `help` dans la console (`help ls`, `help needs`…).│                │
│                │                                                                          │                │
│                │                       (une touche pour fermer)                           │                │
│                │                                                                          │                │
│                │                                                                          │                │
│                └──────────────────────────────────────────────────────────────────────────┘                │
│VXS ❯                                                                                                       │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 F5 exécuter · F6 simuler · F2 console/éditeur · F1 aide · Ctrl-S enregistrer · Ctrl-Q quitter          L1 C1
```


### 3.3 F5 : le tableau s'affiche, la suite est à trois pages (G2, G3)

Capture 3. À 120×30, juste après F5.

```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
┌ Console — ↓ suite plus bas (molette, PgSuiv) ────────────────────────────────────────────────────────────────────────┐
│▶ exécution de demo.vxs                                                                                               │
│Les 5 plus gros fichiers de votre dossier personnel :                                                                 │
│name                size      modified                                                                                │
│──────────────────  ────────  ────────────────                                                                        │
│sauvegarde.zip      2.0 MB    2025-03-01 00:00                                                                        │
│video_vacances.mp4  300.0 kB  2026-12-22 14:18                                                                        │
│notes.txt           80.0 kB   2026-12-22 14:18                                                                        │
│demo.vxs            2.0 kB    2026-12-22 14:18                                                                        │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé · début de la sortie affiché : molette ou PgPréc/PgSuiv pour défiler                                     L1 C1
```


Captures 4 et 5. Après deux PgSuiv : le message de sécurité, qui est le moment fort de la démo, est coupé (avec le HOME long, voir G3).

```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
┌ Console — ↓ suite plus bas (molette, PgSuiv) ────────────────────────────────────────────────────────────────────────┐
│    "VXS",                                                                                                            │
│    "Rust"                                                                                                            │
│  ],                                                                                                                  │
│  "depuis": "2026-12-01 00:00"                                                                                        │
│}                                                                                                                     │
│Bloqué comme prévu → refusé : écriture dans /tmp/claude-0/s/124765867001/scratchpad/home/vxs-test.txt (ajoutez `write │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé · début de la sortie affiché : molette ou PgPréc/PgSuiv pour défiler                                   console
```


```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│  ],                                                                                                                  │
│  "depuis": "2026-12-01 00:00"                                                                                        │
│}                                                                                                                     │
│Bloqué comme prévu → refusé : écriture dans /tmp/claude-0/s/124765867001/scratchpad/home/vxs-test.txt (ajoutez `write │
│Fin de la démo. Modifiez le script et relancez avec F5 !                                                              │
│── terminé ──                                                                                                         │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé · début de la sortie affiché : molette ou PgPréc/PgSuiv pour défiler                                   console
```


### 3.4 Console : commandes, historique, aide

```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│F5 exécute le script du haut ; sa sortie s'affiche ici.                                                               │
│VXS ❯ ls ~ -> first 3                                                                                                 │
│name             type  size    modified          path                                                                 │
│───────────────  ────  ──────  ────────────────  ────────────────────────────────────────────────────────────         │
│Documents        dir   4.1 kB  2026-12-22 14:18  /tmp/claude-0/s/124765867001/scratchpad/home/Documents               │
│Photos           dir   4.1 kB  2026-12-22 14:18  /tmp/claude-0/s/124765867001/scratchpad/home/Photos                  │
│Téléchargements  dir   4.1 kB  2026-12-22 14:18  /tmp/claude-0/s/124765867001/scratchpad/home/Téléchargements         │
│── terminé ──                                                                                                         │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé                                                                                                        console
```


Variable du script absente de la console (G6) :

```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│── terminé ──                                                                                                         │
│VXS ❯ print $total                                                                                                    │
│erreur de nom : variable `$total` inconnue                                                                            │
│  --> <-c>:1:7                                                                                                        │
│   |                                                                                                                  │
│   | print $total                                                                                                     │
│   |       ^^^^^^                                                                                                     │
│── terminé avec le code 1 ──                                                                                          │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé avec le code 1                                                                                         console
```


Échap ne vide pas la ligne rappelée (D3) :

```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│── terminé avec le code 1 ──                                                                                          │
│VXS ❯ ls ~ -> first 3help                                                                                             │
│erreur de type : `first` attend un entier positif, reçu string                                                        │
│  --> <-c>:1:15                                                                                                       │
│   |                                                                                                                  │
│   | ls ~ -> first 3help                                                                                              │
│   |               ^^^^^                                                                                              │
│── terminé avec le code 1 ──                                                                                          │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé avec le code 1                                                                                         console
```


Faute de frappe, bien expliquée :

```text
 VXS — demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│VXS ❯ prnit 3                                                                                                         │
│erreur de commande : commande introuvable : `prnit` — vouliez-vous dire `print` ?                                     │
│  --> <-c>:1:1                                                                                                        │
│   |                                                                                                                  │
│   | prnit 3                                                                                                          │
│   | ^^^^^^^                                                                                                          │
│── terminé avec le code 1 ──                                                                                          │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé avec le code 1                                                                                         console
```


### 3.5 F7 puis F8 sur la démo (G4)

Capture 6. F7 classe en erreur le refus voulu par la démo, et F8 propose de l'autoriser.

```text
 VXS — demo.vxs ●
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read   ~
 11       write  ~/vxs-test.txt
 12   }
 13
 14   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 15   print "Les 5 plus gros fichiers de votre dossier personnel :"
 16   ls ~
 17       -> where .type == "file"
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│Console VXS : tapez une commande puis Entrée (ex. ls . -> first 3).                                                   │
│F5 exécute le script du haut ; sa sortie s'affiche ici.                                                               │
│▶ vérification du script (F7)                                                                                         │
│ligne 45:24  erreur  sera refusé : `~/vxs-test.txt` n'est pas couvert par `write` dans needs                          │
│F8 insère : needs { read ~ write ~/vxs-test.txt }                                                                     │
│▶ vérification du script (F7)                                                                                         │
│ligne 45:24  erreur  sera refusé : `~/vxs-test.txt` n'est pas couvert par `write` dans needs                          │
│F8 insère : needs { read ~ write ~/vxs-test.txt }                                                                     │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 bloc needs inséré                                                                                              console
```


La marge le signale bien avant l'exécution :

```text
 VXS — demo.vxs
 29   # 4. Des données structurées, converties en JSON en une ligne.
 30   let moi = {
 31       nom: "Ana",
 32       langages: ["VXS", "Rust"],
 33       depuis: (date 2026-12-01)
 34   }
 35   print ""
 36   print "Un record converti en JSON :"
 37   $moi -> to json -> print
 38
 39   # 5. La sécurité : ce script n'a pas déclaré `write`, donc écrire est REFUSÉ,
 40   #    par VXS et par le système. L'éditeur l'a signalé AVANT l'exécution
 41   #    (point rouge dans la marge ; F7 liste les problèmes dans la console).
 42   #    À l'exécution, l'erreur est attrapée et affichée.
 43   print ""
 44   try {
 45 ●     "piratage" -> save ~/vxs-test.txt
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│Console VXS : tapez une commande puis Entrée (ex. ls . -> first 3).                                                   │
│F5 exécute le script du haut ; sa sortie s'affiche ici.                                                               │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 ⚠ sera refusé : `~/vxs-test.txt` n'est pas couvert par `write` dans needs                                       L45 C1
```


### 3.6 Modifier la démo : dossier, calcul, erreur (G10)

Capture 7. J'ai remplacé `ls ~` par `ls ~/Photos` (ligne 15), puis ajouté une
moyenne et une variable inconnue. Le ● apparaît pendant la frappe :

```text
 VXS — demo.vxs ●
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~/Photos
 16       -> where .type == "file"
 17       -> sort .size --desc
 18       -> first 5
 19       -> select .name .size .modified
 20       -> print
 21
 22   # 3. Les tailles et les dates se calculent directement.
 23   let fichiers = (ls ~ -> where .type == "file")
 24   let total = ($fichiers -> sum .size)
 25   let recents = ($fichiers -> where .modified > now - 7d -> length)
 26   print ""
 27   let moyenne = $total / ($fichiers -> length)
 28   print "Taille moyenne : $moyenne"
 29 ● print "Plus grosse : $plus_gros.name"
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│Console VXS : tapez une commande puis Entrée (ex. ls . -> first 3).                                                   │
│F5 exécute le script du haut ; sa sortie s'affiche ici.                                                               │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 ⚠ variable `$plus_gros` inconnue                                                                               L29 C38
```


Après F5 : l'erreur est claire. Mais la « Taille moyenne » porte encore sur `~`,
pas sur `~/Photos` (deuxième `ls ~` à la ligne 23).

```text
 VXS — demo.vxs
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~/Photos
 16       -> where .type == "file"
 17       -> sort .size --desc
 18       -> first 5
 19       -> select .name .size .modified
 20       -> print
 21
 22   # 3. Les tailles et les dates se calculent directement.
 23   let fichiers = (ls ~ -> where .type == "file")
 24   let total = ($fichiers -> sum .size)
 25   let recents = ($fichiers -> where .modified > now - 7d -> length)
 26   print ""
 27   let moyenne = $total / ($fichiers -> length)
 28   print "Taille moyenne : $moyenne"
 29 ● print "Plus grosse : $plus_gros.name"
┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│Taille moyenne : 476.4 kB                                                                                             │
│erreur de nom : variable `$plus_gros` inconnue                                                                        │
│  --> demo.vxs:29:22                                                                                                  │
│   |                                                                                                                  │
│   | print "Plus grosse : $plus_gros.name"                                                                            │
│   |                      ^^^^^^^^^^^^^^^                                                                             │
│── terminé avec le code 1 ──                                                                                          │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé avec le code 1 · début de la sortie affiché : molette ou PgPréc/PgSuiv pour défiler                    console
```


### 3.7 Nouveau script de zéro : renommer les photos par date

Script tapé dans l'IDE, appris avec `help mv`, `help format-date`,
`help ends-with` et `help each` :

```text
 VXS — renommer.vxs ●
  1   # Renomme les photos par date de prise : IMG_0001.jpg -> 2026-06-11_10h01.jpg
  2   needs {
  3       write ~/Photos
  4   }
  5
  6   ls ~/Photos
  7   -> where (.name -> ends-with ".jpg")
  8   -> each f {
  9       let nouveau = ($f.modified -> format-date "%Y-%m-%d_%Hh%M")
 10       mv $f.path "~/Photos/${nouveau}.jpg"
 11       print "$f.name → ${nouveau}.jpg"
 12   }
 13

┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│Console VXS : tapez une commande puis Entrée (ex. ls . -> first 3).                                                   │
│F5 exécute le script du haut ; sa sortie s'affiche ici.                                                               │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 F5 exécuter · F6 simuler · F2 console/éditeur · F1 aide · Ctrl-S enregistrer · Ctrl-Q quitter                   L13 C1
```


Capture 8. F6 (simulation) : la destination du `mv` est coupée (G3).

```text
 VXS — renommer.vxs
  1   # Renomme les photos par date de prise : IMG_0001.jpg -> 2026-06-11_10h01.jpg
  2   needs {
  3       write ~/Photos
  4   }
  5
  6   ls ~/Photos
  7   -> where (.name -> ends-with ".jpg")
  8   -> each f {
  9       let nouveau = ($f.modified -> format-date "%Y-%m-%d_%Hh%M")
 10       mv $f.path "~/Photos/${nouveau}.jpg"
 11       print "$f.name → ${nouveau}.jpg"
 12   }
 13

┌ Console — ↓ suite plus bas (molette, PgSuiv) ────────────────────────────────────────────────────────────────────────┐
│▶ simulation de renommer.vxs                                                                                          │
│[DRY] mv /tmp/claude-0/s/124765867001/scratchpad/home/Photos/IMG_0001.jpg /tmp/claude-0/s/124765867001/scratchpad/home│
│IMG_0001.jpg → 2026-06-11_10h01.jpg                                                                                   │
│[DRY] mv /tmp/claude-0/s/124765867001/scratchpad/home/Photos/IMG_0002.jpg /tmp/claude-0/s/124765867001/scratchpad/home│
│IMG_0002.jpg → 2026-07-12_10h02.jpg                                                                                   │
│[DRY] mv /tmp/claude-0/s/124765867001/scratchpad/home/Photos/IMG_0003.jpg /tmp/claude-0/s/124765867001/scratchpad/home│
│IMG_0003.jpg → 2026-08-13_10h03.jpg                                                                                   │
│[DRY] mv /tmp/claude-0/s/124765867001/scratchpad/home/Photos/IMG_0004.jpg /tmp/claude-0/s/124765867001/scratchpad/home│
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé · début de la sortie affiché : molette ou PgPréc/PgSuiv pour défiler                                    L13 C1
```


F5, puis vérification dans la console :

```text
 VXS — renommer.vxs
  1   # Renomme les photos par date de prise : IMG_0001.jpg -> 2026-06-11_10h01.jpg
  2   needs {
  3       write ~/Photos
  4   }
  5
  6   ls ~/Photos
  7   -> where (.name -> ends-with ".jpg")
  8   -> each f {
  9       let nouveau = ($f.modified -> format-date "%Y-%m-%d_%Hh%M")
 10       mv $f.path "~/Photos/${nouveau}.jpg"
 11       print "$f.name → ${nouveau}.jpg"
 12   }
 13

┌ Console ─────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│VXS ❯ ls ~/Photos -> select .name .size                                                                               │
│name                  size                                                                                            │
│────────────────────  ────────                                                                                        │
│2026-06-11_10h01.jpg  150.0 kB                                                                                        │
│2026-07-12_10h02.jpg  300.0 kB                                                                                        │
│2026-08-13_10h03.jpg  450.0 kB                                                                                        │
│2026-09-14_10h04.jpg  600.0 kB                                                                                        │
│── terminé ──                                                                                                         │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé                                                                                                        console
```


`vxs undo`, lancé dans un terminal ordinaire, a tout remis en place.

### 3.8 Profil « à la Windows » sans fichier à la racine (G1)

Capture 9. HOME ne contient que `Desktop/`, `Documents/VXS/`, `Downloads/` et `Pictures/`. Après F5 :

```text
 VXS — /tmp/claude-0/s/124765867001/scratchpad/homewin/Documents/VXS/demo.vxs
  1   # Bienvenue dans VXS !   Appuyez sur F5 : le résultat s'affiche dans la console.
  2   #   En bas, la console : cliquez dedans (ou F2) et tapez une commande,
  3   #   par exemple   ls ~ -> first 3   puis Entrée.    F1 : aide, Ctrl-Q : quitter.
  4   # VXS est un shell où les commandes échangent des VALEURS (tailles, dates,
  5   # tableaux…) au lieu de texte à découper. Lisez, lancez, modifiez !
  6
  7   # 1. Les droits du script : il peut LIRE votre dossier personnel, rien d'autre.
  8   #    Ni écrire, ni lancer de programme, ni aller sur Internet.
  9   needs {
 10       read  ~
 11   }
 12
 13   # 2. ls renvoie un vrai tableau : on filtre, trie et choisit les colonnes.
 14   print "Les 5 plus gros fichiers de votre dossier personnel :"
 15   ls ~
 16       -> where .type == "file"
 17       -> sort .size --desc
┌ Console — ↓ suite plus bas (molette, PgSuiv) ────────────────────────────────────────────────────────────────────────┐
│▶ exécution de demo.vxs                                                                                               │
│Les 5 plus gros fichiers de votre dossier personnel :                                                                 │
│                                                                                                                      │
│                                                                                                                      │
│Taille totale : 0, dont 0 fichier(s) modifié(s) cette semaine                                                         │
│                                                                                                                      │
│Un record converti en JSON :                                                                                          │
│{                                                                                                                     │
│VXS ❯                                                                                                                 │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 terminé · début de la sortie affiché : molette ou PgPréc/PgSuiv pour défiler                                     L1 C1
```


### 3.9 Divers

Capture 10. Accolade non fermée : l'erreur pointe la fin du fichier (G15).

```text
 VXS — syn.vxs
  1   if 3 > 2 {
  2       print "oui"
  3
  4   print "une ligne vraiment très longue qui dépasse largement la largeur de
  5 ●

┌ Console — ↓ suite plus bas (molette, PgSuiv) ────────────────────────────────┐
│▶ exécution de syn.vxs                                                        │
│erreur de syntaxe : `}` manquant pour fermer le bloc                          │
│  --> syn.vxs:5:1                                                             │
│   |                                                                          │
│   |                                                                          │
│   | ^                                                                        │
│VXS ❯                                                                         │
└──────────────────────────────────────────────────────────────────────────────┘
 terminé avec le code 1 · début de la sortie affiché : molette ou PgPréc/PgSuiv
```


Capture 11. `vxs ide` sans fichier : la frappe arrive devant le commentaire d'accueil (D2), puis F5 demande un nom.

```text
 VXS — (nouveau script) ●
  1 ● print 1# Nouveau script VXS — F1 pour l'aide
  2   print "Bonjour"
  3

┌ Console ─────────────────────────────────────────────────────────────────────┐
│Console VXS : tapez une commande puis Entrée (ex. ls . -> first 3).           │
│F5 exécute le script du haut ; sa sortie s'affiche ici.                       │
│VXS ❯                                                                         │
└──────────────────────────────────────────────────────────────────────────────┘
 Enregistrer sous : ▏ (Entrée valider, Échap annuler)                     L1 C8
```


Aide F1 à 80 colonnes, et barre d'état coupée (D5) :

```text
 V┌ Aide — VXS ──────────────────────────────────────────────────────────────┐
  │Script (en haut)                                                          │
  │  F5            exécuter (enregistre d'abord)    F6  simuler : rien n'est │
  │  F7            vérifier                          F8  insérer le bloc need│
  │  Ctrl-S        enregistrer                       Ctrl-Z / Ctrl-Y  annuler│
  │  Échap         arrêter l'exécution               Tab  indenter           │
  │                                                                          │
  │Console (en bas)                                                          │
  │  Entrée        exécuter la commande tapée        ↑ ↓  commandes précédent│
  │  PgPréc/PgSuiv faire défiler                     clear  vider la console │
  │  Chaque commande s'exécute à part : une variable du script n'y existe pas│
  │                                                                          │
  │Partout                                                                   │
  │  F2 ou clic    passer de l'éditeur à la console  molette  faire défiler  │
┌ │  F1            cette aide                        Ctrl-Q  quitter         │─┐
│C│                                                                          │ │
│F│Marge : ● erreur  ▲ attention ; le message s'affiche dans la barre d'état.│ │
│ │Aide du langage : tapez `help` dans la console (`help ls`, `help needs`…).│ │
│ │                                                                          │ │
│ │                       (une touche pour fermer)                           │ │
│ │                                                                          │ │
│V│                                                                          │ │
└─└──────────────────────────────────────────────────────────────────────────┘─┘
 F5 exécuter · F6 simuler · F2 console/éditeur · F1 aide · Ctrl-S enregistrer ·
```


---

## 4. Extension VS Code

| Élément | Constat |
|---------|---------|
| README | Court et clair (coloration, extraits, check, boutons ▶). L'installation depuis le `.vsix` est simple. Il ne cite pas les extraits `main` et `use`. |
| Grammaire | Tokenisée avec `vscode-textmate` sur les 15 `examples/*.vxs` : **aucune fuite d'état** en fin de fichier (pas de chaîne ou de bloc restés ouverts). Interpolations `$x`, `${x}`, `$f.name` et échappement `\$` reconnus. Chaînes simples non interpolées, `#` dans une chaîne ou une URL sans effet, `!git` et `^echo`, tailles et durées, `->`, `\|`, `?`, `??`, `.champ`, `needs { … }` sur plusieurs lignes : tout est correct. Petits manques : voir D13. |
| Extraits | Développés avec leurs valeurs par défaut puis passés à `vxs check`. `needs`, `def`, `for` et `main` sont valides. `if` et `ifelse` utilisent `$x`, variable à remplacer : c'est normal. **`try` est cassé** (G12). `each` et `where` sont des fragments à mettre après un pipeline : c'est normal. |
| Exécuter / simuler | Boutons ▶ dans la barre de titre, envoyés à un terminal « VXS » réutilisé. Le fichier est enregistré avant. Sous Windows, la syntaxe PowerShell suppose que le terminal est PowerShell (D14). |
| Vérifier | `vxs check --json` à l'ouverture et à l'enregistrement, avec un diagnostic *Hint* et une ampoule « Insérer le bloc needs proposé » qui remplace un bloc existant. Même problème que G4 sur la démo. Le message d'erreur `vxs.path` est clair si l'exécutable manque. |

---

## 5. Première impression : « voit-on la puissance du truc » en cinq minutes ?

**Oui, à moitié.** Dans les 30 premières secondes, F5 donne un vrai tableau
trié avec des tailles lisibles (`2.0 MB`) et des dates. Pour quelqu'un qui
vient de `dir`, c'est parlant. La vérification en direct et les erreurs
expliquées font sérieux, presque « IDE pro ». Le ● rouge avant l'exécution,
puis « Bloqué comme prévu », racontent bien l'histoire de la sécurité…

…**à condition de la voir.** Dans une fenêtre Windows standard, elle est à
trois pages plus bas dans une console de 7 lignes, et elle est coupée au
milieu de la phrase si le chemin est long. Le nouveau venu qui suit la consigne « F7 puis F8 » finit par
*autoriser* le piratage. Et sur un vrai profil Windows, le premier tableau
risque d'être vide. Ces trois points (G1, G2, G4) se corrigent en une journée,
et ils transformeraient la démo en vraie vitrine.

L'écriture d'un script réel (les photos) est convaincante : environ dix lignes,
lisibles, simulées avec F6, annulables avec `vxs undo`. Un débutant y arrive
avec `help` seulement. Le manque de copier-coller, de recherche et de
complétion dans l'IDE se fera sentir dès le deuxième jour.

## 6. Score

| Critère | Note |
|---------|------|
| Prise en main (démo, F1, F5) | 6/10 |
| Qualité des messages d'erreur | 8,5/10 |
| Confort d'édition (raccourcis, collage, recherche) | 5/10 |
| Console | 5,5/10 |
| Extension VS Code | 7/10 |
| Documentation d'installation Windows | 6/10 |

**Score global : 6,5 / 10.** Le langage et les diagnostics sont solides. Les
défauts sont surtout dans l'emballage : taille de la console, démo, aide F1,
raccourcis Windows.

### Les cinq corrections les plus rentables

1. Une console plus grande ou redimensionnable, et le retour à la ligne des sorties (G2, G3).
2. Une démo qui analyse `~/Downloads` avec une variable `dossier` en tête, et l'affichage « (aucun fichier) » (G1, G10).
3. Un diagnostic *info* et pas de `write` proposé pour une écriture protégée par `try` (G4).
4. Une aide F1 lisible en entier (G5).
5. Ctrl-F, le collage entre crochets et `catch err` dans l'extrait `try` (G7, G8, G12).
