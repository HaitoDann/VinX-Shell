# Test d'usage — profil débutant (VXS 1.0.0-beta.3)

Date : 2026-12-22 · Binaire : `cargo build --release`, utilisé comme `vxs` dans le `PATH`.
Environnement : Linux, `LANG=fr_FR.UTF-8`, HOME jetable rempli de faux fichiers
(Téléchargements avec PDF/images aux noms accentués, avec espaces et en
MAJUSCULES, une ISO de 45 Mo, des photos, de la musique, un `.cache` caché).

Règle du jeu : je n'ai **jamais utilisé de terminal**. J'apprends uniquement avec
`README.md`, `docs/tutoriel.md`, `docs/depuis-bash.md` et `help` dans le REPL.
Je n'ai pas lu `src/`.

## Résumé

VXS est **agréable dès qu'on tape une ligne qui marche** : messages en
français, suggestions « vouliez-vous dire … ? » très utiles, tableaux lisibles,
`--dry-run` et `vxs undo` rassurants. Trouver les 10 plus gros fichiers du HOME
prend une ligne et un dixième de seconde.

Mais le parcours débutant **casse à deux endroits du tutoriel** :

1. Le premier pipeline sur plusieurs lignes (§3) échoue quand on le *tape*
   ligne par ligne dans le REPL, avec une erreur qui parle d'un `|` que je
   n'ai pas tapé.
2. Le « vrai script » du §9 est faux : le bloc `needs` ne permet pas le `mv`,
   et `vxs check` affirme « aucun problème détecté ».

Ensuite, dès qu'on touche au système de fichiers (dossier absent, droits
manquants), les messages redeviennent ceux du système, **en anglais et sans
piste de correction** (`No such file or directory (os error 2)`,
`Permission denied (os error 13)`), alors que le reste du shell est très
pédagogue.

**Score global : 6/10.** Je continuerais, parce que l'idée (needs, dry-run,
undo) me rassure vraiment. Mais seulement si quelqu'un m'explique les deux
pièges du tutoriel : seul, j'aurais pu abandonner au §3.

## Déroulé

| Tâche | Résultat |
|---|---|
| 1. Tutoriel de bout en bout | Fait. §3 (multiligne tapé) et §9 (needs) échouent tels quels. Le reste marche. |
| 2. Script de rangement avec `needs` | Fait (voir l'annexe), après deux essais : casse des extensions et droits d'écriture sur la source. |
| 3. 10 plus gros fichiers du HOME | Fait en une ligne, instantané. |
| 4. Erreurs volontaires | Les fautes de frappe sont très bien gérées. Les erreurs du système (fichier absent, droits) beaucoup moins. |
| 5. `--dry-run` puis `vxs undo` | Fonctionne. Quelques surprises : option placée après le script, conflit de restauration, `undo` répétés. |

---

## Points relevés, classés par gravité

### Bloquants

#### B1. Le script du tutoriel §9 ne fonctionne pas, et `vxs check` dit qu'il est correct
- **Tapé** : le script du §9 copié tel quel dans `range.vxs` (`read ~/photos`,
  `write ~/archives`, `mv .path ~/archives`), puis `vxs check range.vxs`, puis
  `vxs --dry-run range.vxs`.
- **Obtenu** : `vxs check` répond `range.vxs : aucun problème détecté`. Puis à
  l'exécution, même en simulation :
  ```
  erreur de permission : refusé : écriture dans …/home/photos/IMG_0001.jpg (ajoutez `write …` dans needs)
  ```
- **Attendu** : un exemple de tutoriel qui marche, ou au moins `vxs check` qui
  signale le problème. Le message me dit d'ajouter `write …`, mais j'ai déjà un
  `write` dans needs (pour `~/archives`). Je ne comprends pas qu'il faut *aussi*
  écrire dans `~/photos`, parce que pour moi « déplacer » n'est pas « écrire
  dans le dossier de départ ». Seul `help mv` le dit (« Demande fs.write sur les
  deux »), avec un vocabulaire (`fs.write`) qui n'apparaît pas dans le tutoriel.
- **Suggestion** :
  1. Corriger le tutoriel : `write ~/photos, ~/archives`, et une phrase
     « déplacer ou supprimer un fichier demande `write` sur son dossier ».
  2. Faire détecter ce cas par `vxs check` (`mv`/`rm` dont la source n'est
     couverte que par `read`).
  3. Message d'exécution plus précis : « `mv` retire le fichier de
     `~/photos` : ajoutez `write ~/photos` dans needs ».

#### B2. Le premier pipeline multiligne du tutoriel (§3) échoue quand on le tape
- **Tapé** dans le REPL, ligne par ligne (Entrée à chaque ligne), comme le
  tutoriel le demande (« Tapez les exemples dans le REPL ») :
  ```
  ls .
      -> where .size > 1kb
      -> sort .size --desc
      -> select .name .size
  ```
- **Obtenu** : `ls .` s'exécute seul, puis chaque ligne suivante donne :
  ```
  erreur de syntaxe : commande ou valeur attendue, trouvé `|`
     |     -> where .size > 1kb
     |     ^^
  ```
  Finir une ligne par `->` ne marche pas non plus (`trouvé la fin du fichier`).
  En revanche, un `{` ouvert passe bien à la ligne suivante, et **coller** les
  quatre lignes d'un coup fonctionne.
- **Attendu** : que le REPL attende la suite, ou que le tutoriel me dise de
  tout écrire sur une ligne ou de coller le bloc. Le message me parle de `|`
  alors que j'ai tapé `->` : je crois avoir fait une faute que je ne vois pas.
- **Suggestion** :
  1. Dans le REPL, continuer la saisie quand une ligne finit par `->` ou quand
     la ligne suivante commence par `->`.
  2. À défaut, une note dans le tutoriel : « dans le REPL, écrivez-le sur une
     ligne ou collez le bloc entier ».
  3. Dans le message, afficher le symbole tapé (`->`), pas `|`, et ajouter :
     « une ligne ne peut pas commencer par `->` dans le REPL : mettez tout le
     pipeline sur une ligne ».

### Gênants

#### G1. `vxs script.vxs --dry-run` est refusé sans explication
- **Tapé** : `vxs ranger.vxs --dry-run` (l'ordre naturel : « lance ça, en
  simulation »).
- **Obtenu** : `erreur de syntaxe : option inconnue --dry-run (voir --help)`. Le
  `--help` en question est celui de *mon* script, qui ne parle pas de dry-run.
- **Attendu** : que ça marche, ou un message « `--dry-run` est une option de
  vxs : écrivez `vxs --dry-run ranger.vxs` ».
- **Suggestion** : reconnaître ce cas précis (le script a un `main` sans option
  `--dry-run`) et donner la bonne commande.

#### G2. Les erreurs du système arrivent brutes, en anglais, sans piste
- **Tapé / obtenu** :
  - `ls ~/Telechargements` (sans accents, faute très courante) →
    `…/home/Telechargements : No such file or directory (os error 2)`.
  - `mkdir ~/a/b/c` → `…/a/b/c : No such file or directory (os error 2)`.
  - `ls -la` (habitude venue de bash) → `…/travail/-la : No such file or directory (os error 2)`.
  - En utilisateur normal, `open prive.txt` (fichier de root en 600) →
    `Permission denied (os error 13)`.
- **Attendu** : la qualité des autres messages de VXS (`prnit` →
  « vouliez-vous dire `print` ? »).
- **Suggestion** : traduire les erreurs système courantes et proposer une
  correction :
  - dossier voisin au nom proche → « vouliez-vous dire `~/Téléchargements` ? » ;
  - `mkdir` dont le parent manque → « ajoutez `--parents` » ;
  - argument qui commence par `-` et ressemble à une option bash → « options
    de ls : `--all`, `--recursive` » ;
  - droits manquants → propriétaire et droits du fichier, et une piste (« ce
    fichier appartient à root ; essayez `!sudo …` »).

#### G3. `cp` vers un dossier interdit accuse le mauvais fichier
- **Tapé** (en utilisateur normal) : `cp ventes.csv /etc/`.
- **Obtenu** : `erreur de e/s : …/nob/ventes.csv : Permission denied (os error 13)`.
  Or `ventes.csv` m'appartient et se lit très bien : c'est `/etc` qui est
  interdit en écriture.
- **Attendu** : `/etc/ventes.csv : écriture refusée`.
- **Suggestion** : rapporter le chemin de destination quand c'est l'écriture
  qui échoue.

#### G4. `mv` vers un dossier qui n'existe pas renomme le fichier en silence
- **Tapé** : le script du §9 corrigé, sans avoir créé `~/archives` (le tutoriel
  ne dit pas de le créer).
- **Obtenu** : code 0, aucun message. Ma photo est devenue un **fichier**
  nommé `~/archives`. Avec une deuxième photo, le script aurait échoué avec
  « existe déjà ».
- **Attendu** : une erreur, ou au moins un avertissement, quand la destination
  d'un `mv` *dans une boucle* n'existe pas.
- **Suggestion** :
  1. Dans le tutoriel, ajouter `mkdir ~/archives --parents` au début de `main`.
  2. Faire signaler par `vxs check` (ou un avertissement à l'exécution) un
     `mv x dossier` dans un `each`/`for` quand `dossier` n'existe pas.
  3. Option envisageable : une syntaxe explicite « dans le dossier »
     (`mv x ~/archives/`, avec `/` final) qui échoue si le dossier manque.

#### G5. `vxs undo` : un conflit sans explication, et des annulations en chaîne sans garde-fou
- **Tapé** : `vxs ranger.vxs`, puis je recrée un `contrat.pdf` dans
  Téléchargements, puis `vxs undo`, puis encore `vxs undo`.
- **Obtenu** :
  ```
  ✗ …/Documents/PDF/contrat.pdf → …/Téléchargements/contrat.pdf : impossible de remettre en place
  ```
  Puis le second `vxs undo` a annulé, sans demander, une **ancienne commande
  du REPL** sans rapport (`save grosses.json`, fichier supprimé).
  Par ailleurs, le dossier `Documents/PDF` créé par `mkdir` reste après
  l'annulation.
- **Attendu** : la raison (« un fichier du même nom existe déjà : il est gardé,
  l'original reste dans … ») et ce que je peux faire. Pour le second undo, voir
  ce qui va être annulé avant que ce soit fait.
- **Suggestion** :
  1. Donner la raison du conflit et l'emplacement de l'original.
  2. Avant d'annuler, demander confirmation quand l'exécution annulée n'est pas
     la plus récente que l'utilisateur pense (autre script, autre dossier ou
     plus de quelques minutes), ou toujours afficher « annuler `<repl>` du
     14:21 : `save grosses.json` ? [o/N] ».
  3. Retirer aussi les dossiers créés s'ils sont vides, ou dire qu'ils restent.

#### G6. `print "x" -> save f` crée un fichier vide en silence
- **Tapé** : `print "x" -> save p.txt` (traduction naïve de
  `echo x > f`, d'après la ligne `cmd > f` → `cmd -> save f` de
  depuis-bash.md).
- **Obtenu** : `x` affiché à l'écran, code 0, `p.txt` **vide**.
- **Attendu** : `p.txt` qui contient `x`, ou une erreur.
- **Suggestion** : avertir quand `save` reçoit `nothing` (« `print` affiche et
  ne transmet rien : écrivez `"x" -> save p.txt` »), et ajouter la ligne
  `echo x > f` → `"x" -> save f` dans depuis-bash.md.

#### G7. Rien n'aide à reconnaître une extension, quelle que soit la casse
- **Contexte** : ranger les PDF et les images de Téléchargements.
- **Tapé** : `if ($f.name -> ends-with ".pdf")` (inspiré de depuis-bash.md).
- **Obtenu** : `releve_banque.PDF`, `logo.GIF` et `IMG_2041.jpeg` sont ignorés
  sans message. J'ai dû inventer
  `$images -> each { $nom -> ends-with $it } -> contains true` après un
  `-> lower`. J'ai aussi deviné `else if`, qui marche mais que je n'ai trouvé
  dans aucune doc.
- **Attendu** : un champ `ext` dans `ls` (ou une option `--ignore-case`), et un
  exemple « trier des fichiers par type » dans le tutoriel.
- **Suggestion** : ajouter `.ext` (en minuscules) aux records de `ls`,
  documenter `else if`, et ajouter au tutoriel un exemple du genre
  `where .ext in [pdf, jpg, png]`.

#### G8. Les opérateurs collés donnent un message qui n'explique pas la règle
- **Tapé** : `if $x>3 { print "ok" }`.
- **Obtenu** : ``erreur de syntaxe : `{` attendu, trouvé `>3` ``.
- **Attendu** : « entourez les opérateurs d'espaces : `$x > 3` ». La règle est
  bien dans le README, mais le message ne la rappelle pas.
- **Suggestion** : reconnaître `>N`, `<N`, `==x` collés et proposer la forme
  avec espaces.

#### G9. `help` ne connaît pas les mots du langage
- **Tapé** : `help for`, `help if` (et pareil pour `let` et `def`).
- **Obtenu** : ``erreur de nom : aucune aide pour `for` ; tapez `help` pour la liste``.
- **Attendu** : une petite fiche par mot-clé, c'est ce qu'un débutant cherche
  en premier.
- **Suggestion** : fiches `help if/for/let/def/try/needs`, ou au moins renvoyer
  vers `help syntaxe`. Remplacer aussi `fs.write` par `write` dans `help mv`,
  `help rm`, etc., pour garder le vocabulaire du bloc `needs`.

### Détails

| # | Ce que j'ai tapé ou lu | Ce que j'ai obtenu | Ce que j'attendais | Suggestion |
|---|---|---|---|---|
| D1 | README, « Limites connues » | « Pas de contrôle des tâches (Ctrl-Z, bg, fg) » et « L'interpolation n'accepte que des variables » | Une doc cohérente : le même README présente `jobs/fg/bg` et `"$( … )"` plus haut | Supprimer ces deux lignes devenues fausses |
| D2 | `help` | `Sujets : modules, undo, flux, syntaxe, needs, erreurs, fonctions, modules, securite, outils` | `modules` une seule fois | Dédoublonner |
| D3 | `ls . -> gros 10kb` (aucun résultat) ; `vxs ranger.vxs` qui réussit | Rien du tout à l'écran | Un indice : « (aucun élément) » ; pour un script qui déplace des fichiers, un résumé | Afficher `(liste vide)` dans le REPL |
| D4 | `cd ~/Documents/PDF` (dossier absent) | « … n'est pas un dossier » | « … n'existe pas » | Distinguer « absent » et « pas un dossier » |
| D5 | `ls . ->` dans le REPL | « trouvé la fin du fichier » | Il n'y a pas de fichier dans le REPL | « fin de la ligne » dans le REPL |
| D6 | Erreur dans un `if` à l'intérieur d'un `for` | Le `^^^^` commence deux colonnes avant `mv` (`ranger.vxs:12:11` pour un `mv` en colonne 13) | Le soulignement exactement sous `mv` | Corriger le calcul de colonne dans les blocs imbriqués |
| D7 | `undo` dans le REPL | « commande introuvable : `undo` » | « vouliez-vous dire `vxs undo` ? » | Suggestion dédiée (idem `check`, `trust`) |
| D8 | `vxs range.vxs --help` (script du §9) | L'aide ne reprend pas le commentaire « Range les photos… » | Le commentaire du tutoriel, puisque le README dit qu'il est repris | Le commentaire est au-dessus de `needs`, pas de `main` : prendre aussi le commentaire d'en-tête, ou déplacer celui du tutoriel |
| D9 | `vxs --dry-run ranger.vxs` | `[DRY] mkdir …/Images` alors que le dossier existe (avec `--parents`) ; destination affichée tantôt avec le nom du fichier, tantôt sans | Ne simuler que ce qui changerait ; un format constant | Sauter les `mkdir --parents` de dossiers qui existent ; toujours afficher la destination finale |
| D10 | README, première lecture | Landlock, seccomp, Job Object, bytecode… dès le début ; « Depuis les sources » donne `cargo install` puis `cargo build` | Un « Démarrer en 2 minutes » : ouvrir un terminal, taper `vxs`, puis le tutoriel | Un paragraphe d'accueil, avant « Principes » |
| D11 | `help for` | Catégorie « erreur de nom » | Une simple information, pas une erreur | Message neutre |

---

## Ce qui a bien marché

- **Suggestions de fautes de frappe excellentes** : `prnit` → `print`, `sl` →
  `ls`, `$nmo` → `$nom`, `.szie` → `.size` **avec la liste des champs
  disponibles**. C'est exactement ce qu'il faut à un débutant.
- **Messages de type clairs** : `"5" == 5` → « convertissez d'abord avec
  `into int` » ; `for f in ls .` → « écrivez "ls" pour du texte ou $ls pour
  une variable ».
- **Garde-fous** : `rm ~` refusé, `rm dossier` → « ajoutez --recursive »,
  `cp` sur un fichier existant → « ajoutez --force ». Je me sens protégé.
- **Noms avec espaces et accents** (`facture EDF mars.pdf`, `notes réunion.txt`)
  gérés sans rien faire de spécial, et bien affichés entre guillemets dans
  `[DRY]`.
- **Tâche 3 en une ligne**, lisible et instantanée :
  `ls ~ --recursive --all -> where .type == "file" -> sort .size --desc -> first 10 -> select .name .size`.
  Les tailles en Mo sont tout de suite compréhensibles.
- **`--dry-run`** : sortie `[DRY] mv a b` très claire, et une simulation
  n'occupe pas la corbeille.
- **`vxs undo`** : les fichiers rangés sont revenus à leur place en une
  commande, `--dry-run` et `--list` sont lisibles.
- **`vxs check`** propose un bloc `needs` correct pour les lectures et les
  programmes (`read ~/Images`, `run du`).
- **`--help` généré** pour un script avec `main` : agréable et gratuit.
- **`help syntaxe`** : une page qui résume l'essentiel, je l'ai relue souvent.
- **Tout est en français**, y compris l'aide. Seuls les messages du système
  (G2) détonnent.
- `echo` et `cat` marchent quand même (programmes externes) : les réflexes
  copiés d'Internet ne cassent pas tout.

## Score

**6/10 — « est-ce que je continuerais à utiliser VXS ? » : oui, avec de
l'aide.**

Ce qui ferait monter la note vite :
1. Corriger les deux exemples du tutoriel (B1, B2). C'est peu de travail et
   c'est le premier contact.
2. Traduire les erreurs du système et y ajouter une piste (G2, G3).
3. Accepter `vxs script.vxs --dry-run` ou donner la bonne commande (G1).

Avec ces trois corrections, je mettrais 8/10.

---

## Annexe : script de rangement final (tâche 2)

```vxs
# Range le dossier Téléchargements : PDF vers Documents/PDF, images vers Images.
needs {
    write ~/Téléchargements, ~/Documents/PDF, ~/Images
}

def main() {
    mkdir ~/Documents/PDF ~/Images --parents
    let images = [".jpg", ".jpeg", ".png", ".gif"]
    for f in (ls ~/Téléchargements -> where .type == "file") {
        let nom = ($f.name -> lower)
        if ($nom -> ends-with ".pdf") {
            mv $f.path ~/Documents/PDF
            print "PDF    : $f.name"
        } else if ($images -> each { $nom -> ends-with $it } -> contains true) {
            mv $f.path ~/Images
            print "image  : $f.name"
        }
    }
}
```

Résultat : 3 PDF (dont `releve_banque.PDF`) et 4 images (dont `logo.GIF`,
`IMG_2041.jpeg`) rangés ; `ubuntu.iso`, `setup.zip` et `notes réunion.txt`
laissés en place ; `vxs undo` remet tout comme avant (sauf le dossier
`Documents/PDF`, qui reste).

Premier essai, refusé à l'exécution (et pourtant validé par `vxs check`) :
`read ~/Téléchargements` seul, sans `write`, ce qui empêche `mv` (voir B1).
