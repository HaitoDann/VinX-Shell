# Tutoriel VXS

Ce tutoriel se lit dans l'ordre, en une demi-heure. Tapez les exemples dans
le REPL (`vxs` sans argument) : tous ceux de cette page sont vérifiés par
les tests du projet.

## 1. Premiers pas

```vxs
print "Bonjour"
ls .
pwd
```

`ls` ne renvoie pas du texte mais un **tableau** : une liste de records
`{name, type, size, modified, path}`. C'est toute la différence avec bash :
les commandes s'échangent des valeurs typées, pas des lignes à découper.

`help` liste les commandes ; `help ls` détaille une commande ;
`help syntaxe` résume la syntaxe.

## 2. Valeurs et variables

```vxs
let nom = "Ana"
let age = 32
let poids = 1.5mb
let delai = 30s
print "Bonjour $nom, tu as $age ans"
print "Dans un an : $($age + 1)"
```

Chaque valeur a un type : `int`, `float`, `size` (`10kb`, `2mb`, `1kib`),
`duration` (`500ms`, `5min`, `2h`), `date`, `string`, `path`, `bool`,
`null`, liste `[1, 2, 3]`, record `{nom: "a", n: 1}`.

Une variable est fixe ; pour la modifier, déclarez-la avec `let mut` :

```vxs
let mut total = 0
for n in [1, 2, 3] { total = $total + $n }
print $total
```

Une variable est **toujours un seul argument** : un nom de fichier avec
des espaces n'est jamais coupé en deux.

## 3. Pipelines

`->` (ou `|`) passe la valeur à l'étape suivante. `.champ` désigne un
champ de l'élément courant.

```vxs
ls . ->
    where .size > 1kb ->
    sort .size --desc ->
    select .name .size
```

Dans le REPL, une ligne qui se termine par `->` continue à la ligne
suivante. Dans un script, vous pouvez aussi commencer les lignes par `->`.

`each` transforme chaque élément (`$it` est l'élément) :

```vxs
[1, 2, 3] -> each { $it * 10 }
ls . -> each { print .name }
```

Les pipelines sont des **flux** : `first 3` arrête la lecture dès que
trois éléments sont trouvés, même sur un très gros fichier.

```vxs
range 1 1000000000 -> where $it % 7 == 0 -> first 3
```

## 4. Conditions et boucles

```vxs
let n = 7
if $n > 5 { print "grand" } else { print "petit" }
let taille = if $n > 5 { "grand" } else { "petit" }
for f in (ls .) { print $f.name }
let mut i = 0
while $i < 3 { i = $i + 1 }
```

Une closure est un bloc qu'on garde dans une variable : `let gros = { |f| $f.size > 1mb }`, puis `ls . -> where $gros` ou `call $gros $f`.
`match` choisit un cas selon une valeur : `match $f.type { "file" { … } "dir" { … } else { … } }`.
`while` répète tant que la condition est vraie ; dans `for` et `while`,
`break` sort de la boucle et `continue` passe au tour suivant.
`( … )` donne le résultat d'une commande. `$l.0` est le premier élément
d'une liste, `$l.-1` le dernier.

## 5. Données : JSON, CSV, YAML…

`open` décode selon l'extension ; `save` encode.

```vxs
let c = {nom: "serveur", port: 8080}
$c -> to json
"{\"a\": 1}" -> from json
```

Dans un script :

```text
open ventes.csv -> where .montant > 100 -> save grosses.json
```

## 6. Erreurs

Toute erreur arrête le script, sauf si vous la gérez :

```vxs
let conf = open ./absent.json ?
let hote = $conf.host ?? "localhost"
try { error "boum" } catch err { print $err.message }
```

`?` donne `null` au lieu d'une erreur, `??` une valeur par défaut.

## 7. Fonctions

```vxs
def double(n: int) { $n * 2 }
def gros(limite: size = 1mb) { $in -> where .size > $limite }
print (double 21)
ls . -> gros 10kb
```

Un paramètre avec `= valeur` est optionnel ; `--nom` est un interrupteur.

## 8. Programmes externes

Un nom inconnu de VXS lance le programme du même nom. Écrivez `!` devant
pour être sûr que c'est bien le programme (et non une commande VXS) :

```text
!git status
!git log --oneline -> lines -> first 5
```

`-> lines` découpe la sortie en lignes, lues au fur et à mesure.

## 9. Un vrai script, avec ses permissions

```text
# Range les photos de plus d'un mois.
needs {
    write ~/photos
    write ~/archives
}

def main(dossier: path = ~/photos) {
    ls $dossier
        -> where .modified < (now - 30d)
        -> each { mv .path ~/archives }
}
```

- `needs` déclare ce que le script a le droit de faire ; tout le reste est
  refusé, par VXS et par le noyau (Landlock, seccomp).
- Déplacer un fichier, c'est le retirer de son dossier : `mv` demande donc
  `write` sur le dossier de départ **et** sur celui d'arrivée (`write`
  permet aussi de lire).
- `vxs check range.vxs` vérifie le script et propose le bloc `needs`.
- `vxs --dry-run range.vxs` montre ce qui serait fait, sans rien faire.
- `vxs undo` annule la dernière exécution (les fichiers passent par une
  corbeille).
- Chaque action qui modifie le système est notée dans le journal d'audit.
- `vxs range.vxs --help` affiche l'aide générée depuis `main`.

## 10. Au quotidien

- Ctrl-Z suspend un programme ; `jobs`, `fg`, `bg` le reprennent.
- `history --here` : les commandes lancées dans ce dossier.
- `~/.config/vxs/config.vxs` : vos fonctions et votre invite (`def prompt()`).
- `vxs chsh` fait de VXS votre shell par défaut (il teste avant).

Suite : [je viens de bash](depuis-bash.md), puis `help needs`,
`help flux` et `help securite`.
