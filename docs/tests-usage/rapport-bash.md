# Test d'usage : un habitué de bash essaie VXS 1.0.0-beta.3

*Testeur : utilisateur de bash depuis 10 ans, exigeant et sceptique. VXS
appris uniquement par `README.md`, `docs/depuis-bash.md`, `docs/tutoriel.md`
et `help` (jamais par `src/`). Binaire : `cargo build --release`,
`./target/release/vxs`. HOME jetable avec de faux fichiers (projet web,
logs de 2 000 et 1 000 000 lignes, fichiers à espaces, fichiers vieux de
40-50 jours, petit dépôt git). Linux, terminal piloté par tmux et `script`.*

## Résumé

Les **scripts** sont la bonne surprise : une fois la syntaxe apprise, les cinq
scripts tournent, sont plus lisibles et plus sûrs qu'en bash, et `--dry-run`,
`vxs undo`, `main()` avec `--help` généré, `vxs check` et `needs` n'ont pas
d'équivalent sérieux en bash. Le script de renommage (espaces → tirets),
le cauchemar classique de bash, a marché du premier coup.

Le **REPL comme shell de tous les jours** n'est pas prêt. Trois défauts
bloquants : le REPL **se ferme tout seul** (`Input/output error`) dès qu'on
tape une commande introuvable (une faute de frappe comme `gti status`
suffit) ; la **complétion des chemins relatifs ignore `cd`** ; la complétion
insère `Photos\ vacances/`, syntaxe que VXS refuse ensuite. Ajoutez l'absence
de globs (`*.log`), de `while`/`break`/`continue`, de `cd -`, et des
opérateurs bash (`&&`, `>`, `2>/dev/null`, `&`) **pris silencieusement comme
des arguments** : `mkdir a && cd a` crée trois dossiers `a`, `&&` et `cd`.

`vxs convert` est honnête sur ce qu'il ne sait pas faire, mais sur des
scripts réels (pas des jouets) il traduit 30 à 50 % des lignes, et deux fois
il produit du code **faux sans le signaler** (un glob devenu chaîne
littérale, `continue` devenu programme externe, `$f` devenu `$env.f`).

**Note d'adoption : 5/10** — pour les scripts d'administration, oui dès
maintenant (7/10) ; comme shell interactif, non tant que les bloquants ne
sont pas corrigés (3/10).

## Frictions, classées par gravité

Format : *tapé* → *obtenu* / *attendu* — suggestion.

### Bloquant

1. **Le REPL se ferme sur une commande introuvable.**
   Tapé `gti status` (ou `prnit 3`, `!commande-inexistante`, `!!`, `q!git`) →
   le message d'erreur s'affiche, l'invite `✗1` revient, puis
   `vxs : Input/output error (os error 5)` et le shell **se termine avec le
   code 0**. Reproduit 7 fois sur 8 sous tmux, et aussi avec `script -qec`.
   Avec `VXS_JOBS=0`, le REPL survit : le problème vient du contrôle des
   tâches (reprise du terminal après un lancement raté ?). Comme shell de
   connexion (`vxs chsh`), une faute de frappe ferme la session ssh.
   *Attendu* : erreur, puis invite. *Suggestion* : test de non-régression
   « commande introuvable dans un pty » ; ne jamais sortir sur EIO sans
   réessayer de reprendre le terminal.

2. **La complétion des chemins relatifs ignore `cd`.**
   Démarré dans `~`, `cd projets` puis `ls si`+Tab → rien ; `ls Pho`+Tab →
   complète `Photos vacances/`… qui est dans `~`, pas dans `~/projets`.
   Démarré dans `/`, `cd` puis `ls us`+Tab → `usr/`. Les chemins absolus et
   `~/…` se complètent bien. *Suggestion* : le compléteur doit lire le
   dossier courant de VXS, pas celui du processus au démarrage.

3. **La complétion produit une syntaxe que VXS refuse.**
   `ls Pho`+Tab → `ls Photos\ vacances/` puis Entrée →
   `` erreur de syntaxe : `ls` accepte au plus 1 argument(s) ``.
   *Attendu* : `ls "Photos vacances/"`. *Suggestion* : compléter avec des
   guillemets, ou accepter `\ ` dans un mot nu.

4. **Pas de globs, nulle part.** `ls *.txt` → `…/*.txt : No such file or
   directory` ; `!ls *.txt` → `ls: cannot access '*.txt'` (le motif est
   passé tel quel au programme). Impossible d'écrire `!gzip *.log`,
   `!tar czf x.tgz *.conf`, `rm *.tmp`. Le README utilise pourtant
   `ls *.jpg -> each --parallel { … }` dans la section « En parallèle ».
   L'équivalent documenté, `ls . -> where (.name -> ends-with ".txt")`, est
   correct mais 5 fois plus long. *Suggestion* : une commande `glob "*.log"`
   (liste de chemins, utilisable comme arguments) au minimum, et le
   développement des motifs pour les programmes externes en interactif.

5. **Les opérateurs bash deviennent des arguments, sans avertissement.**
   - `mkdir a && cd a` → crée les dossiers `a`, `&&`, `cd`, puis
     « a : File exists ». *Attendu* : erreur de syntaxe « `&&` n'existe pas
     en VXS : allez à la ligne, une erreur arrête déjà la suite ».
   - `print "x" > f.txt` → affiche `x > f.txt`, aucun fichier.
   - `!ls /nope 2>/dev/null` → `ls: cannot access '2>/dev/null'`.
   - `!sleep 2 &` → `sleep: invalid time interval '&'`.
   `vxs check` ne dit rien et propose même `write &&, cd, x` dans `needs`.
   *Suggestion* : `&&`, `||`, `>`, `>>`, `2>`, `&`, `|&` en mot nu =
   erreur de syntaxe avec l'équivalent VXS (`-> save`, `try`, `bg`…).

6. **Pas de `while`, `break`, `continue`.** `for … { if … { continue } }` →
   `` commande introuvable : `continue` `` ; `while $i < 3 { … }` →
   `` `:` attendu après la clé `` (le bloc est lu comme un record : message
   incompréhensible). Une boucle « réessayer jusqu'à ce que le serveur
   réponde » ne s'écrit pas. *Suggestion* : `while`, `break`, `continue`
   (et un message clair d'ici là : « `while` n'existe pas, voir … »).

### Gênant

7. **`"$stamp.tar.gz"` lit un champ.** → `` impossible de lire le champ `tar`
   d'une valeur de type string ``. Documenté (`${nom}.txt`), mais c'est *le*
   réflexe bash, et l'erreur arrive à l'exécution. *Suggestion* : sur une
   variable de type string, `vxs check` et le REPL proposent `${stamp}.tar.gz`.

8. **Comparer un `path` à un `string` donne `false` en silence.**
   `ls $dest -> where .path == $archive` (où `$archive` est une chaîne
   construite par interpolation) → aucun résultat, puis « champ `size` d'une
   valeur de type nothing ». La doc dit pourtant que comparer deux types
   différents est une erreur. Et `into path` n'existe pas
   (`type inconnu path`). *Suggestion* : erreur explicite, ou comparaison
   path/string par texte ; ajouter `into path`.

9. **`ls fichier` échoue** (`Not a directory`). Pas de `stat`, pas de
   `basename`/`dirname` : pour la taille d'une archive, j'ai dû relister le
   dossier et filtrer par nom ; pour le nom d'un dossier,
   `$src -> split "/" -> last`. Un `path` n'a pas de champs (`(~/x.txt).name`
   → erreur). *Suggestion* : `ls` d'un fichier = un record ; champs
   `.name`, `.parent`, `.ext` sur les `path`.

10. **`try` n'est pas une expression** (`let code = try { … } catch err { 0 }`
    → « mot nu `try` inattendu »), alors que `if` l'est. Contourné avec
    `http get … ?` puis `$r.status? ?? 0`, qui est d'ailleurs élégant.

11. **`group-by` refuse une liste de textes.** `$types -> group-by .` ou
    `group-by $it` → erreur ; il faut `each { {type: $it} } -> group-by .type`.
    *Suggestion* : `group-by` sans argument (ou un `uniq --count`, l'idiome
    `sort | uniq -c` est partout).

12. **Pas de sortie d'erreur.** `print --stderr` n'existe pas ; impossible
    d'écrire `echo "…" >&2`. *Suggestion* : `print --err` (ou `eprint`).

13. **Pas d'`export` ni de `VAR=x cmd`.** `export FOO=bar` → introuvable ;
    `$env.FOO = "bar"` → erreur de syntaxe. Rien dans la doc. Contournement :
    `!env FOO=bar cmd`. *Suggestion* : documenter (ou ajouter) la façon de
    définir une variable d'environnement.

14. **La complétion des commandes défile au lieu de lister.** `gi`+Tab →
    `gi-compile-repository`, Tab → `gi-decompile-typelib`… ; `ls -> so`+Tab →
    `soffice` avant `sort`. En bash, Tab Tab montre la liste. *Suggestion* :
    menu des candidats, commandes intégrées en premier après `->`.

15. **`vxs convert` produit du code faux sans le signaler** (voir tableau) :
    `for f in "$DIR"/*\ *` → `for f in ["${DIR}/* *"]` (une chaîne littérale) ;
    `continue` → `!continue` et `run continue` dans `needs` ; `$f` de
    `while read f` → `$env.f` ; `count=0` → `count = "0"` (texte) ; `$ko` →
    `${env.ko}` mais `$ok` → `${ok}`. Et la ligne `# DANGER` `curl … | sh`
    reste **active** : je m'attendais à la trouver commentée.
    `vxs check` déclare « aucun problème » sur la version convertie du
    nettoyage, qui supprime `$env.f`.

16. **Erreur sur `$env.x` absent : la liste de toutes les variables.**
    Exécuter la conversion du script 2 (`$env.f`) affiche 200 noms de
    variables d'environnement sur une ligne (dont des noms de jetons
    et de clés d'API) et suggère
    `` `._` ``. Les valeurs ne sont pas montrées, mais c'est illisible et
    bavard sur ce qu'il y a dans l'environnement. *Suggestion* : 5 noms
    proches au plus.

17. **Doc contradictoire.** « Limites connues » du README : « Pas de contrôle
    des tâches (Ctrl-Z, `bg`, `fg`) », alors qu'ils marchent (et sont décrits
    plus haut). L'exemple `ls *.jpg` (globs inexistants). `help` liste deux
    fois `modules` dans « Sujets ».

18. **Performances sur gros fichier.** Log de 46 Mo (1 M lignes) : script 3
    en VXS **2,5 s**, bash (`grep | sed | sort | uniq -c`) **0,6 s**. Le
    `find` regex sur le texte entier coûte 1,6 s à lui seul ;
    `open … -> lines -> where (… contains "ERROR") -> length` prend 0,45 s.
    Sur les petits volumes, aucune différence (démarrage ~7 ms).

### Détail

19. `sleep 1` → « attend une durée, reçu int » : bon message, mais
    `1` → `1s` serait toléré par tout le monde.
20. `cd -` → « …/- n'est pas un dossier ». Très utilisé en bash.
21. `ls -la` → `…/-la : No such file`. Un message « options : `--all` »
    aiderait le réflexe.
22. `$?` → « `$` doit être suivi d'un nom de variable » ; le code est visible
    dans l'invite (`✗1`), mais pas lisible dans une variable connue de la doc.
23. Pas d'`alias` ni de `source` (`def` dans `config.vxs` remplace `alias` :
    à dire dans `depuis-bash.md`).
24. `ls` affiche par défaut une colonne `path` en chemin absolu, très large ;
    la taille d'un dossier (4.1 kB) n'a pas de sens. Tri alphabétique
    non naturel (`f29`, `f3`, `f30`).
25. Le pager des grands tableaux efface la sortie en quittant (`q`) : la liste
    n'est plus visible à l'écran ensuite.
26. Sans `$USER`, l'invite affiche `?@vm`.
27. `--age 45` pour un paramètre `duration` → refusé ; normal, mais un
    exemple d'unité dans l'aide générée (`--age 30d`) aiderait.

## Ce qui manque vraiment à un utilisateur de bash

Par ordre d'importance : globs (`*.log`), `while`/`break`/`continue`,
redirection d'erreur (`2>/dev/null`, `>&2`), `cd -`, `export`/`VAR=x cmd`,
`&` (lancer en arrière-plan directement), `$?`, `basename`/`dirname`/`stat`
intégrés, `sort | uniq -c` en une étape.

## Les 5 scripts : bash, VXS écrit à la main, `vxs convert`

Lignes utiles (hors commentaires et lignes vides) / caractères.

| # | Tâche | bash | VXS | Temps de rédaction VXS | `vxs convert` |
|---|---|---|---|---|---|
| 1 | Sauvegarde datée .tar.gz | 8 l / 316 c | 9 l / 410 c | 3 essais (`$stamp.tar`, path ≠ string) | 5 lignes sur 8 à traduire |
| 2 | Nettoyage > 30 jours | 9 l / 259 c | 8 l / 340 c | 1er essai | boucle perdue, code faux (`$env.f`) |
| 3 | Erreurs de log par type | 5 l / 218 c | 9 l / 318 c | 3 essais (`find`, `group-by`) | 2 lignes à traduire, variables non définies |
| 4 | Renommage espaces → tirets | 13 l / 294 c | 12 l / 427 c | 1er essai | code faux (glob → chaîne, `!continue`) |
| 5 | Serveurs + rapport | 14 l / 526 c | 15 l / 866 c | 2 essais (`try` expression) | 9 lignes à traduire sur 14 |

Durées d'exécution comparables (8 à 27 ms) sauf sur le gros log (voir 18).

### 1. Sauvegarde datée

```bash
#!/bin/bash
set -euo pipefail
SRC="${1:-$HOME/projets/site}"
DEST="$HOME/sauvegardes"
mkdir -p "$DEST"
STAMP=$(date +%Y-%m-%d_%H%M%S)
ARCHIVE="$DEST/$(basename "$SRC")-$STAMP.tar.gz"
tar -czf "$ARCHIVE" -C "$(dirname "$SRC")" "$(basename "$SRC")"
echo "Sauvegarde créée : $ARCHIVE ($(du -h "$ARCHIVE" | cut -f1))"
```

```vxs
# Sauvegarde datée d'un dossier en .tar.gz
def main(src: path = ~/projets/site) {
    let dest = ~/sauvegardes
    mkdir $dest --parents
    let stamp = now -> format-date "%Y-%m-%d_%H%M%S"
    let nom = "$($src -> split "/" -> last)-${stamp}.tar.gz"
    archive create "$dest/$nom" $src
    let taille = (ls $dest -> where .name == $nom -> first).size
    print "Sauvegarde créée : $dest/$nom ($taille)"
}
```

Verdict : VXS gagne en clarté (`archive create`, pas de `-C dirname
basename`), perd sur `basename` et la taille d'un fichier. `--help` généré
gratuitement. **convert** : garde `mkdir -p`, abandonne tout le reste
(`${1:-…}`, `$(…)`).

### 2. Nettoyage des fichiers de plus de 30 jours

```bash
#!/bin/bash
set -euo pipefail
DIR="${1:-$HOME/tmp}"
count=0
while IFS= read -r -d '' f; do
  echo "Suppression : $f"
  rm -rf "$f"
  count=$((count + 1))
done < <(find "$DIR" -mindepth 1 -maxdepth 1 -mtime +30 -print0)
echo "$count élément(s) supprimé(s)"
```

```vxs
# Supprime ce qui n'a pas été modifié depuis plus de 30 jours.
def main(dir: path = ~/tmp, --age: duration = 30d) {
    let vieux = (ls $dir --all -> where .modified < now - $age)
    for f in $vieux {
        print "Suppression : $f.path"
        rm $f.path --recursive
    }
    print "$($vieux -> length) élément(s) supprimé(s)"
}
```

Verdict : **le meilleur argument pour VXS.** `.modified < now - 30d` se lit
tout seul (contre `-mtime +30`, `-print0`, `IFS= read -r -d ''`). Et surtout :
`vxs --dry-run` montre chaque `rm`, puis `vxs undo` a restauré les 4 éléments
supprimés. En bash, ce script ne s'essaie pas sans peur.
**convert** : boucle `while` perdue, `$f` traduit en `$env.f`, `count`
devient du texte ; `vxs check` le déclare sans problème.

### 3. Extraction des erreurs d'un log, comptage par type

```bash
#!/bin/bash
set -euo pipefail
LOG="${1:-$HOME/logs/app.log}"
total=$(grep -c "ERROR" "$LOG" || true)
echo "Total erreurs : $total"
grep "ERROR" "$LOG" | sed -E 's/.*ERROR \[([^]]+)\].*/\1/' | sort | uniq -c | sort -rn
```

```vxs
# Compte les erreurs d'un log, par type.
def main(log: path = ~/logs/app.log) {
    let types = (open $log -> find 'ERROR \[([^\]]+)\]')
    print "Total erreurs : $($types -> length)"
    $types
        -> each { {type: $it} }
        -> group-by .type
        -> sort .count --desc
        -> select .count .group
}
```

Verdict : bash reste plus court et 4 fois plus rapide sur 46 Mo. VXS est
plus lisible (pas de `sed` à déchiffrer) et la sortie est un vrai tableau
réutilisable (`-> save erreurs.csv`). Le détour `each { {type: $it} }` est
laid. **convert** : la pipeline externe est bien reprise
(`!grep | !sed | !sort | !uniq -c | !sort -rn`), mais `$LOG` et `$total`
y sont utilisés sans être définis.

### 4. Renommage en masse (espaces → tirets)

```bash
#!/bin/bash
set -euo pipefail
DIR="${1:-.}"
for f in "$DIR"/*\ *; do
  [ -e "$f" ] || continue
  base=$(basename "$f")
  new=$(echo "$base" | tr -s ' ' '-')
  if [ -e "$DIR/$new" ]; then
    echo "Existe déjà : $new" >&2
    continue
  fi
  mv -- "$f" "$DIR/$new"
  echo "$base -> $new"
done
```

```vxs
# Remplace les espaces par des tirets dans les noms de fichiers.
def main(dir: path = .) {
    for f in (ls $dir -> where ($it.name -> contains " ")) {
        let nouveau = ($f.name -> replace ' +' '-' --regex)
        let cible = "$dir/$nouveau"
        if (exists $cible) {
            print "Existe déjà : $nouveau"
        } else {
            mv $f.path $cible
            print "$f.name -> $nouveau"
        }
    }
}
```

Verdict : marché du premier coup, y compris `  double  espace.txt`. Aucun
guillemet à surveiller, `mv` refuse d'écraser de toute façon, `--dry-run` et
`undo` en prime. Manque : `print` vers stderr, `continue`.
**convert** : dangereux, le glob devient la chaîne `"${DIR}/* *"` et
`continue` un programme externe.

### 5. Boucle sur des serveurs, test HTTP, rapport

(`ping` absent de la machine de test : test HTTP sur un serveur local, port
8765 ; deux hôtes joignables, deux non.)

```bash
#!/bin/bash
LISTE="${1:-$HOME/serveurs.txt}"
RAPPORT="$HOME/rapport_serveurs.txt"
ok=0; ko=0
echo "Rapport du $(date '+%d/%m/%Y %H:%M')" > "$RAPPORT"
while read -r srv; do
  [ -z "$srv" ] && continue
  code=$(curl -s -o /dev/null -m 3 -w '%{http_code}' "http://$srv:8765/" || echo "000")
  if [ "$code" = "200" ]; then
    echo "OK   $srv ($code)" | tee -a "$RAPPORT"; ok=$((ok+1))
  else
    echo "KO   $srv ($code)" | tee -a "$RAPPORT"; ko=$((ko+1))
  fi
done < "$LISTE"
echo "Résumé : $ok OK, $ko KO" | tee -a "$RAPPORT"
```

```vxs
# Vérifie chaque serveur de la liste et écrit un rapport.
def main(liste: path = ~/serveurs.txt, --port: int = 8765) {
    let rapport = ~/rapport_serveurs.txt
    let resultats = (open $liste -> lines -> where ($it -> trim) != "" -> each srv {
        let r = http get "http://${srv}:$port/" --full --timeout 3s ?
        let code = $r.status? ?? 0
        {serveur: $srv, code: $code, etat: (if $code == 200 { "OK" } else { "KO" })}
    })
    $resultats -> select .etat .serveur .code
    let ok = ($resultats -> where .etat == "OK" -> length)
    let ko = ($resultats -> length) - $ok
    let entete = "Rapport du $(now -> format-date "%d/%m/%Y %H:%M")"
    let corps = ($resultats -> each { "$it.etat   $it.serveur ($it.code)" } -> join "\n")
    "$entete\n$corps\nRésumé : $ok OK, $ko KO\n" -> save $rapport --force
    print "Résumé : $ok OK, $ko KO"
}
```

Verdict : plus long, mais **plus juste** : la version bash, écrite par un
habitué, affiche `000000` pour un hôte injoignable (`curl -w` écrit `000`
*puis* `|| echo 000` en ajoute un). `each --parallel 8 srv` parallélise en
un mot. Une version avec `!curl` et `needs { run curl }` sans `net` montre
le confinement : curl ne peut rien joindre (bon), mais `vxs check` ne
prévient pas qu'il faudra `net`. **convert** : 9 lignes sur 14 à
traduire ; `$ok`/`$code` utilisés sans définition.

### `vxs convert` en général

Sur un script jouet (variables, `echo`, `mkdir -p`, `if [ -f ]`,
`for x in a b c`, tube + `>`), la traduction est **propre et correcte**, le
`needs` proposé est exact, et `curl | sh` est repéré. Sur mes 5 scripts
réels, il échoue sur tout ce qu'un vrai script contient :
`${1:-défaut}`, `$(…)`, `$((…))`, `while read`, `||`, `;`, globs. Il ne
devine pas, c'est sain, mais il devrait **commenter** plutôt que traduire
faussement (globs, `continue`, variables de boucle) et commenter aussi les
lignes `DANGER`. Score : utile comme aide-mémoire, pas comme traducteur.

## Le REPL, 30 minutes comme shell interactif

| Essai | Résultat |
|---|---|
| `cd`, `pwd`, `ls`, `cd ~`, invite avec dossier et branche git | ✓ (invite `testeur@vm ~/projets/site (master) ✗1 2.3s #` très réussie) |
| `cd -` | ✗ |
| Tab sur chemins relatifs après `cd` | ✗ bloquant (voir 2, 3) |
| Tab sur `~/…`, chemins absolus, champs (`.size`, `$c.port`), options (`--recursive`) | ✓ |
| Flèches, Ctrl-R, `history 5` (tableau avec dossier, durée, code) | ✓ très bien |
| `!!` | ✗ et ferme le REPL |
| `git status`, `git diff \| head -3`, `git commit -m "deux mots"`, `!git log -> lines -> first 1` | ✓ |
| `cat f \| grep x`, `which git`, `du -sh` (programmes externes et tubes) | ✓ |
| `ls -> !grep serv` | ✗ « record ne peut pas être passée » ; `ls -> each { .name } -> !grep serv` ✓ |
| `ls -> to csv -> !grep …` | ✓ |
| `!yes` puis Ctrl-C | ✓ « interrompu », invite `✗130` |
| `!sleep 100`, Ctrl-Z, `jobs`, `bg`, `vim`, Ctrl-Z, `fg 2`, `:q` | ✓ parfait, `exit`/Ctrl-D prévient des tâches suspendues |
| Grand tableau (80 lignes) → pager, `/f42`, `q` | ✓ (mais la sortie disparaît après `q`) |
| Saisie multiligne (`for … {` Entrée … `}`) | ✓ |
| Faute de frappe (`gti`, `prnit 3`) | ✗ bloquant : le REPL se ferme (voir 1) |
| `export`, `alias`, `source`, `$?`, `&`, `2>/dev/null`, `*.txt` | ✗ |

## Comparaison honnête

**Longueur** : VXS est 10 à 60 % plus long en caractères (mots-clés `let`,
`def main`, `->`, options longues `--parents`, `--recursive`). Le nombre de
lignes est équivalent. En interactif, la différence se sent
(`ls . -> where (.name -> ends-with ".log")` contre `ls *.log`).

**Lisibilité** : nettement meilleure. Je relirai `where .modified < now - 30d`
dans six mois ; pas `find -mtime +30 -print0 | while IFS= read -r -d ''`.
Les messages d'erreur sont excellents (position, flèche, suggestion
`vouliez-vous dire`).

**Vitesse de rédaction** : plus lente au début (environ 2 fois pour ces
5 scripts, avec la doc ouverte), surtout à cause des pièges `$x.ext`,
`try` non-expression, `group-by` et l'absence de `while`. Mais beaucoup moins
de temps passé à **déboguer** : aucun problème de guillemets ou d'espaces.

**Mieux qu'en bash** : noms à espaces sans effort ; erreurs qui arrêtent
tout (avec pipefail des programmes) ; `--dry-run` et `vxs undo` ; `main()`
typé avec `--help` généré ; durées et tailles littérales (`30d`, `5mb`) ;
`http`, `archive`, `open x.csv/json` intégrés ; `needs` + Landlock vérifié
(curl réellement privé de réseau) ; historique structuré ; Ctrl-Z/jobs ;
l'invite par défaut.

**Pire qu'en bash** : REPL instable (fermeture sur faute de frappe) ;
complétion relative cassée ; pas de globs ; pas de `while`/`break`/
`continue` ; opérateurs bash avalés sans erreur ; pas de stderr ; pas
d'`export` ; manipulations de chemins pauvres (`basename`, `dirname`,
`stat`) ; plus lent sur les gros fichiers texte.

## Ce qui m'a convaincu

- `vxs --dry-run nettoyage.vxs` puis `vxs undo` : la première fois de ma vie
  qu'un script de suppression s'annule d'une commande.
- Le renommage espaces → tirets juste du premier coup.
- `def main(dir: path = ~/tmp, --age: duration = 30d)` : arguments typés,
  valeur par défaut, `--help`, sans `getopts`.
- `http get … --full --timeout 3s ?` et `?? 0` : la gestion d'erreur la plus
  courte que j'aie vue dans un shell.
- `needs { run curl }` sans `net` : curl ne sort vraiment pas.
- Ctrl-Z / `jobs` / `fg` / `bg`, et `history` en tableau avec le dossier.

## Note : est-ce que je l'adopterais ?

**5/10.**

- Pour écrire des scripts d'administration (sauvegardes, nettoyages,
  renommages, rapports) : **7/10**, oui, surtout pour tout ce qui supprime ou
  déplace des fichiers. Il faudrait `while`/`break`/`continue`, un `glob` et
  `print --err` pour monter à 8-9.
- Comme shell interactif par défaut : **3/10**, non. Un shell qui se ferme sur
  une faute de frappe et dont la complétion se trompe de dossier ne passe pas
  la première journée. Corriger les points 1 à 3 (et refuser `&&`/`>`/`2>`
  avec un message clair) suffirait à rendre l'essai sérieux.
