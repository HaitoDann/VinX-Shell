# Je viens de bash

Ce guide montre l'équivalent VXS des habitudes bash. L'idée générale :
en bash tout est du texte qu'on découpe ; en VXS les commandes s'échangent
des **valeurs typées** (nombres, tailles, dates, listes, records).

`vxs convert script.sh -o script.vxs` traduit un script bash existant et
marque `# À TRADUIRE` et `# DANGER` ce qu'il faut revoir à la main.

## Les pièges de bash qui disparaissent

| bash | Le problème | VXS |
|---|---|---|
| `rm $f` | un nom avec espaces devient deux fichiers | `rm $f` : toujours un seul argument |
| `cmd1; cmd2` | `cmd2` tourne même si `cmd1` échoue (sans `set -e`) | toute erreur arrête le script |
| `cat f \| grep x \| cut -d, -f2` | découpage de texte fragile | `open f.csv -> where .col == "x"` |
| `[ $a -gt 5 ]` | crochets, espaces, guillemets oubliés | `if $a > 5 { … }` |
| `eval "$cmd"` | injection de code | n'existe pas |
| `curl … \| sh` | exécute ce qu'on télécharge | `vxs convert` le marque `# DANGER` |

## Tableau de correspondance

| bash | VXS |
|---|---|
| `nom="Ana"` | `let nom = "Ana"` |
| `echo "Bonjour $nom"` | `print "Bonjour $nom"` |
| `echo "${nom}.txt"` | `print "${nom}.txt"` |
| `$(commande)` | `(commande)` ou `"$( … )"` dans un texte |
| `$((a + 1))` | `$a + 1` |
| `$((7 / 2))` → 3 | `7 // 2` → 3 (et `7 / 2` → 3.5) |
| `if [ -f x ]; then … fi` | `if (exists x) { … }` |
| `for f in *.txt; do … done` | `for f in (ls *.txt) { … }` |
| `while [ $n -lt 10 ]; do … done` | `while $n < 10 { … }` (avec `break`, `continue`) |
| `while read l; do … done < f` | `open f -> lines -> each { … }` |
| `cmd \|\| echo "raté"` | `try { cmd } catch err { print "raté" }` |
| `${VAR:-défaut}` | `$env.VAR ?? "défaut"` |
| `$1`, `$@` | `def main(a: string) { … }` ou `$args` |
| `function f() { … }` | `def f(x: int) { … }` |
| `ls -la` | `ls . --all` |
| `ls *.log` | `ls *.log` (motif sur le dernier élément du chemin) |
| `a && b` | `a` puis `b` sur la ligne suivante (ou `a; b`) : une erreur arrête déjà le script |
| `a \|\| b` | `try { a } catch { b }` |
| `cmd > f`, `2>/dev/null` | `cmd -> save f` ; `try { … } catch { … }` |
| `find . -name "*.log"` | `ls . --recursive -> where (.name -> ends-with ".log")` |
| `du -sh dossier` | `ls dossier --recursive -> sum .size` |
| `wc -l f` | `open f -> lines -> length` |
| `head -n 5` | `first 5` |
| `tail -n 5` | `last 5` |
| `sort -u` | `sort -> uniq` |
| `grep motif f` | `open f -> lines -> where ($it -> contains "motif")` |
| `sed 's/a/b/g'` | `replace "a" "b"` |
| `jq .host conf.json` | `(open conf.json).host` |
| `cmd > f` | `cmd -> save f` |
| `cmd >> f` | `cmd -> save f --append` |
| `cmd &` puis `fg` | Ctrl-Z, `bg`, `fg`, `jobs` |
| `read -s mdp` | `let mdp = input "mot de passe" --secret` |
| `sudo cmd` | `!sudo cmd` |

## Lancer un programme

Tout nom qui n'est pas une commande VXS lance le programme du même nom.
Écrivez `!` devant pour l'indiquer clairement : `!git status`. C'est ce que
`vxs check` conseille, car une future commande VXS du même nom ne
changerait alors pas le sens du script.

La sortie d'un programme est du texte ; `-> lines` la découpe en lignes,
`-> from json` la décode :

```text
!git log --oneline -> lines -> first 5
!docker inspect web -> from json -> first
```

## Les calculs

```vxs
print (7 / 2)
print (7 // 2)
print (1.5mb + 512kb)
print (2h + 30min)
```

Comparer deux types différents est une erreur (`"5" == 5`) : convertissez
avec `into int`, `into float`… Seul `null` se compare à tout.

## Ce qui reste comme en bash

- `cd`, `pwd`, `ls`, `cp`, `mv`, `rm`, `mkdir` existent ;
- Ctrl-C, Ctrl-Z, l'historique (flèches, Ctrl-R) ;
- `-c "code"`, les scripts lancés par `vxs script.vxs` ;
- un script sans bloc `needs` a tous les droits, comme en bash ;
- connecté en ssh, les commandes que VXS ne comprend pas (scp, rsync, git
  distant) sont relayées à `sh`.

## Ce que VXS ajoute

- `needs { … }` : un script ne peut faire que ce qu'il déclare ;
- `--dry-run` : voir ce qui serait fait ;
- `vxs undo` : annuler la dernière exécution ;
- un journal d'audit de toutes les modifications ;
- `secret` : un mot de passe jamais affiché ni écrit dans un journal.

Retour au [tutoriel](tutoriel.md).
