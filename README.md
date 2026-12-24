# VXS — VinX Shell

Un shell sécurisé écrit en Rust, futur shell officiel de VinX OS. Il tourne d'abord sous Linux.

## Principes

- **Valeurs typées** (`string`, `int`, `float`, `size`, `duration`, `date`, `path`, `list`, `record`, `secret`). Rien n'est jamais redécoupé : une variable vaut toujours **un seul** argument, et l'injection est impossible par construction.
- **Toute erreur arrête le script**, y compris un programme externe qui renvoie un code non nul.
- **Permissions déclarées** en tête de script avec un bloc `needs { … }`, facultatif. Avec `needs`, un script n'a **que** les droits déclarés. Sans `needs`, il fonctionne comme en bash, sauf en mode strict (`VXS_STRICT=1`) où il est refusé.
- **Confinement par le noyau** (Landlock + seccomp sous Linux, Job Object sous Windows) : un programme externe lancé depuis un script ne peut lire, écrire et se connecter au réseau que dans les limites de `needs`.
- **`vxs undo`** : `rm`, `mv`, `cp`, `mkdir` et `save` passent par une corbeille ; la dernière exécution s'annule d'une commande.
- **Secrets** : une valeur `secret` n'est jamais affichée ni journalisée.
- **`--dry-run`** : toute action qui modifie le système (programme externe, `mkdir`, `rm`, `cp`, `mv`, `save`) est affichée au lieu d'être faite.
- **Modules WebAssembly** : `wasm ./calcul.wasm add 40 2` appelle une fonction écrite en Rust, C… et compilée en WASM, pour le calcul qui doit aller vite. Le module tourne dans un bac à sable : il ne reçoit ni fichiers, ni réseau, ni programmes (un module qui en demande est refusé), sa mémoire et son temps sont limités par `needs`, et il faut `read` sur le fichier.
- **`--profile`** affiche à la fin le temps passé sur chaque ligne ; **`--step`** exécute pas à pas (Entrée = suivant, `v` = variables, `c` = continuer, `q` = arrêter).
- **Journal d'audit** automatique de chaque action et de chaque refus de permission.
- **Pas de `sh -c`** : les programmes externes reçoivent un argv direct.

## Installation et utilisation

### Sans rien compiler

À chaque envoi sur GitHub, la CI produit deux binaires (onglet **Actions**, puis le dernier run, section **Artifacts**) :
- **`vxs-linux-x86_64`** : un binaire statique qui fonctionne sur n'importe quelle distribution Linux 64 bits, sans dépendance. Rendez-le exécutable (`chmod +x vxs`) et placez-le dans `/usr/local/bin`.
- **`vxs-windows-x86_64`** : `vxs.exe`, à placer dans un dossier du `PATH`.
- **`vxs-vscode`** : l'extension VS Code (`code --install-extension vxs-vscode.vsix`).

### Depuis les sources

Il faut Rust 1.80 ou plus récent (https://rustup.rs). Les commandes sont les mêmes sous Linux et Windows.

```bash
cargo install --path .                      # installe `vxs` dans ~/.cargo/bin
cargo build --release
./target/release/vxs                        # REPL avec coloration syntaxique
./target/release/vxs examples/02_pipeline.vxs
./target/release/vxs --dry-run examples/05_dry_run.vxs
./target/release/vxs -c 'print (1 + 2)'
./target/release/vxs check mon_script.vxs     # vérifie sans exécuter
./target/release/vxs ide mon_script.vxs       # petit IDE dans le terminal
```

### VXS comme shell par défaut : `vxs chsh`

```bash
vxs chsh --dry-run   # montre ce qui sera fait
vxs chsh             # essai, ajout à /etc/shells (sudo), puis chsh
```

- À la connexion (console, ssh), VXS reprend les réglages écrits pour sh : `/etc/profile` et `~/.profile` (PATH, langue…). Comme bash, `ssh hôte commande` ne les lit pas.
- `git push`/`git clone` vers cette machine, `scp`, `sftp`, `rsync` et les outils qui envoient des commandes sh par ssh marchent sans réglage : VXS confie à `/bin/sh` ce qui n'est pas du VXS (inscrit au journal d'audit).
- Une erreur dans `~/.config/vxs/config.vxs` n'empêche jamais d'ouvrir la session ; `vxs --no-config` démarre sans configuration.
- Pour revenir en arrière : `chsh -s /bin/bash`.

### L'IDE intégré : `vxs ide`

Un éditeur dans le terminal, à la manière de PowerShell ISE, sous Linux comme
sous Windows (et à travers SSH) : le script en haut, une console en bas.
- même coloration que le REPL, indentation automatique, annuler/rétablir (Ctrl-Z/Ctrl-Y) ;
- vérification en direct : ● erreur et ▲ attention dans la marge, message dans la barre d'état ; **F7** liste les problèmes dans la console ;
- **F5** exécute le script, **F6** le simule (`--dry-run`) : la sortie s'affiche dans la console, à partir de son début ; Échap arrête ;
- la **console** : on y tape une commande VXS puis Entrée (↑ ↓ pour les précédentes, `clear` la vide) ; chaque commande s'exécute à part ;
- **F2** ou un clic passe de l'éditeur à la console ; la molette et PgPréc/PgSuiv font défiler ;
- **F8** insère le bloc `needs` proposé ; **F1** affiche l'aide ; Ctrl-S enregistre, Ctrl-Q quitte.

### Extension VS Code

Le dossier `editors/vscode` contient une extension sans dépendance : coloration, extraits (`needs`, `def`, `for`, `try`…), `vxs check` à l'enregistrement avec correction rapide pour le bloc `needs`, boutons ▶ exécuter / simuler. Voir `editors/vscode/README.md`.

### Confort du REPL

- **Ctrl-C** interrompt la commande en cours (code de sortie 130 pour un script) sans quitter le REPL.
- `help`, `help ls`, `help needs`, `help erreurs`… : l'aide en français.
- **Complétion des champs** : après un `.`, Tab propose les champs connus du type produit à gauche (`ls ~ -> where .s` → `.size`, `$conf.p` → `$conf.port`, colonnes d'un `open x.csv`, champs de `disk`, `sandbox`, `history`…).
- **Grands tableaux navigables** : un tableau plus haut que le terminal s'ouvre dans une vue défilante (↑↓/jk, PgUp/PgDn, ←→, `/` recherche, `n` suivant, `q` quitter). `VXS_PAGER=0` désactive.
- **Historique structuré** : `history` rend un tableau {date, command, dir, duration, status} ; `history 20`, `history --here` (dossier courant), `history --failed`. Les secrets y sont masqués ; fichier `~/.local/state/vxs/history.jsonl` (ou `VXS_HISTORY_FILE`), droits 600.
- **Coloration** : commandes intégrées, programmes trouvés et commandes introuvables (rouge) se distinguent ; tailles et durées (`5mb`, `30s`), champs (`.size`), pipeline `->`, verbes de `needs`, fonctions définies avec `def`, `secret`/`reveal` et le `^` des programmes ont chacun leur couleur ; `{ ( [` changent de teinte selon leur profondeur ; une variable jamais définie (`$recent` au lieu de `$recents`) est soulignée en rouge pendant la frappe.
- **Ctrl-Z, `jobs`, `fg`, `bg`** (Linux) : Ctrl-Z suspend le programme au premier plan (vim, less, un long `!make`…) et rend l'invite ; `jobs` liste les tâches, `fg` en reprend une, `bg` la laisse continuer en arrière-plan (sa fin est annoncée avant l'invite). `exit` prévient s'il reste des tâches suspendues. Concerne les programmes externes lancés au premier plan du REPL, pas les scripts ni les commandes intégrées ; `VXS_JOBS=0` désactive.
- **Échec d'un programme** : dans le REPL, un programme externe qui se termine en échec (`!grep` sans résultat, Ctrl-C à l'invite de `sudo`, session `ssh` dont la dernière commande a échoué) a déjà expliqué pourquoi ; VXS ajoute seulement une ligne discrète `↳ sudo : code 1` et l'invite affiche le code. Le reste de la ligne n'est pas exécuté, `try` l'attrape toujours, et un script s'arrête avec le message complet.
- **Suggestions** : `prnit 3` → « vouliez-vous dire `print` ? », aussi pour les variables (`$nmo` → `$nom`), les champs et `vxs check`.
- **Fichier de configuration** `~/.config/vxs/config.vxs` (Windows : `%APPDATA%\vxs\config.vxs`), exécuté au démarrage du REPL. Il peut définir des fonctions et une invite :

```vxs
def prompt() { "$env.USER ▸ " }
def ll(d: path) { ls $d -> sort .name --desc }
```

### Langue (français / anglais)

Les messages, l'aide (`help`) et `vxs --help` s'affichent en français ou en
anglais selon la langue du système : `LC_ALL`, `LC_MESSAGES` puis `LANG`
(une valeur commençant par `fr` donne le français, toute autre l'anglais ;
`C`/`POSIX` ne comptent pas ; si aucune n'est définie, comme sous cron, c'est
le français). Sous Windows, c'est la langue de l'interface.
`VXS_LANG=fr` ou `VXS_LANG=en` l'impose. Les mots-clés, les noms de champs et
les données (par exemple l'état `suspendu` dans `jobs`) ne changent pas :
un script donne le même résultat dans les deux langues.

Versions et compatibilité : [CHANGELOG](CHANGELOG.md).
Guides : [tutoriel](docs/tutoriel.md) · [je viens de bash](docs/depuis-bash.md) · [exploitation (cron, systemd)](docs/exploitation.md)
· English: [tutorial](docs/en/tutorial.md) · [coming from bash](docs/en/from-bash.md)

## La syntaxe en 8 règles

1. **Une commande, c'est un nom suivi d'arguments** : `ls ~/docs`. Un mot qui commence par une lettre en tête de ligne est une commande. `!nom` force un programme externe (`!./build.sh`) ; l'ancienne forme `^nom` reste acceptée, mais `^` est une touche morte sur les claviers français (`^echo` devient vite « êcho »). Dans un script, `vxs check` signale un programme appelé sans `!` : une future commande de VXS du même nom prendrait sa place.
2. **`let` crée une variable, `$` la lit** : `let nom = "Ana"`, puis `print $nom`. `let mut` la rend modifiable (`n = $n + 1`). Pour un champ : `$f.size`.
3. **Interpolation** : `"Bonjour $nom"`, `"$f.name"`, ou `"${nom}.txt"` pour coller du texte juste après. Le résultat reste une seule chaîne. `\$` écrit un dollar. Les guillemets simples `'…'` n'interpolent pas.
4. **`->` transmet une valeur** à l'étape suivante, sur une ou plusieurs lignes (`|` reste accepté) :
   ```vxs
   ls ~/photos
       -> where .size > 5mb and .modified > now - 7d
       -> sort .modified
   ```
5. **`.champ` désigne un champ de l'élément en cours**, dans `where`, `each`, `sort` et `select` : `.size`, `.name`.
6. **`if`, `for`, `while`, `each` et `def` utilisent des accolades** : `if $x > 3 { … } else { … }`, `for f in (ls .) { … }`, `while $n < 10 { … }` (avec `break` et `continue`), `match $t { "file" { … } "dir", "link" { … } else { … } }`, les closures `let gros = { |f| $f.size > 1mb }` (utilisées par `where $gros` ou `call $gros $f` ; elles copient les variables visibles et n'ont pas plus de droits que le script), et `ls . -> each { print .name }` (`$it` désigne l'élément, ou `each f { … }` pour le nommer).
7. **Les unités se lisent naturellement** : tailles `5mb`, durées `30s`, `5min`, `7d`, dates `now - 7d`.
8. **`needs { … }` en tête, si on veut restreindre le script** :
   ```vxs
   needs {
       read   ~/docs
       write  ~/backup
       run    git, gzip
       time   5min
   }
   ```

Les opérateurs doivent être entourés d'espaces (`$x > 3`), ce qui lève toute ambiguïté avec les options comme `-la`.

### Erreurs

Toute erreur arrête le script, sauf si on la gère explicitement :

```vxs
let conf = open ./conf.json ?        # `?` : null au lieu d'une erreur
let hote = $conf.host ?? "localhost" # `??` : valeur par défaut si null ou erreur
try {
    rm ./vieux --recursive
} catch err {
    print "échec ($err.kind) : $err.message"
}
error "message"                      # lève une erreur
exit 2                               # termine (jamais attrapé par try)
let n = try { open ./n.txt -> into int } catch e { 0 }   # try donne aussi une valeur
```

`$err` contient `kind` et `message`, plus selon l'erreur : `path` (fichier), `program` et `code` (programme externe), `status`, `url` et `body` (requête `http`).

Codes de sortie d'un script : `0` réussite, `1` erreur, `2` erreur de syntaxe, `3` permission refusée, `4` délai `time` dépassé, `130` Ctrl-C ; `exit N` choisit le sien.

### Fonctions

```vxs
def taille(dossier: path) {
    let mut total = 0b
    for f in (ls $dossier) { total = $total + $f.size }
    $total                           # la dernière valeur est renvoyée
}
def gros(seuil: size) { $in -> where .size > $seuil }   # $in : entrée du pipeline

let t = taille ~/docs
ls ~/docs -> gros 1mb
```

Une fonction ne voit que ses paramètres, `$in`, `$env` et `$args`, jamais les variables de l'appelant. Types possibles : `any`, `bool`, `int`, `float`, `size`, `duration`, `date`, `string`, `path`, `list`, `record`, `nothing`. `return` permet de sortir plus tôt.

### Paramètres facultatifs et options

```vxs
def copier(src: path, dst: path = ./sauvegarde, --force, --max: int = 10) { … }

copier ./a                       # dst prend sa valeur par défaut
copier ./a ./b --force --max 3
```

`nom = valeur` rend un paramètre facultatif. `--nom` est un interrupteur (`true` s'il est donné). `--nom: type = valeur` est une option qui attend une valeur.

### Modules et scripts avec arguments

Un gros script se découpe en plusieurs fichiers :

```vxs
# lib/fichiers.vxs : un module ne contient que des def (et des use)
def taille(dossier: path) { ls $dossier -> sum .size }
```

```vxs
# range.vxs
use ./lib/fichiers.vxs           # chemin relatif au script

# Range un dossier et montre les gros fichiers.
def main(dossier: path = ., --seuil: size = 1mb, --tri) {
    print (taille $dossier)
}
```

- Si un script définit `main`, VXS l'appelle avec les arguments de la ligne de commande, convertis selon leur type : `vxs range.vxs ~/Téléchargements --seuil 5mb --tri`.
- `vxs range.vxs --help` affiche une aide générée à partir de la signature de `main` et du commentaire placé juste au-dessus.
- Un module ne déclare pas de `needs` : c'est le script principal qui fixe les droits de tout le programme. Chaque module n'est chargé qu'une fois, un import circulaire est refusé, et deux fonctions de même nom provoquent une erreur.
- Avec `vxs trust`, un module modifié depuis sa validation est refusé comme un script ; avec `--require-trust`, chaque module doit avoir été validé.

Voir `examples/11_modules.vxs` et `examples/lib/`.

### Modules installés : `vxs add`

```bash
vxs add https://github.com/ana/vxs-meteo@v1.2   # dépôt git, version facultative
```

1. Le dépôt est téléchargé dans un dossier temporaire (sans sous-modules, sans liens symboliques, sans le transport `ext::` de git).
2. VXS affiche **les droits que le module utilisera** : le bloc `needs` déduit de son code par `vxs check` (fichiers lus et écrits, programmes lancés, sites joints par `http`). C'est le script qui l'utilise qui devra les accorder.
3. Après confirmation (`--yes` pour ne pas demander), le module est installé dans `vxs_modules/meteo/` et `vxs.lock` note la source, la version, le **commit exact** et l'**empreinte SHA-256** de ses fichiers.

Dans un script : `use meteo` (le fichier `meteo.vxs` ou `mod.vxs` du module, cherché dans `vxs_modules/` du dossier du script ou de ses parents).

- `vxs install` réinstalle exactement ce que dit `vxs.lock`, et refuse si le contenu téléchargé n'a pas la même empreinte.
- `vxs modules` liste les modules et signale ceux qui ont été modifiés sur le disque.
- `vxs remove meteo` retire un module.

Un module est un dépôt git qui contient `nom.vxs` (ou `mod.vxs`) à sa racine ; un préfixe `vxs-` dans le nom du dépôt est retiré (`vxs-meteo` → `meteo`).

### Un seul exécutable : `vxs build`

```bash
vxs build range.vxs -o range       # Windows : -o range.exe
./range ~/Téléchargements --seuil 5mb
```

L'exécutable contient VXS, le script et tous les modules qu'il importe : il fonctionne sur une machine sans VXS (même système et même architecture). Tous ses arguments vont au script (`--help` affiche l'aide de `main`). Les `needs`, le confinement, la corbeille et le journal d'audit s'appliquent comme pour `vxs range.vxs`. Le contenu est lu en mémoire, rien n'est extrait sur le disque.

### Depuis bash : `vxs convert`

```bash
vxs convert sauvegarde.sh -o sauvegarde.vxs
```

Traduit les constructions courantes : variables, `echo`, `cd`, `mkdir -p`, `rm [-rf]`, `cp [-r]`, `mv`, `if [ … ]` (`-f`, `-d`, `-z`, `-n`, `=`, `-eq`, `-lt`…), `for x in a b c`, `exit`, commandes externes, tubes simples, redirections `>` et `>>`. En tête, le bloc `needs` correspondant est proposé en commentaire.

Le reste n'est **jamais deviné** : `$(…)`, `$1`, `&&`, fonctions, `while`, `case`, motifs `*.log`… sont gardés en commentaire `# À TRADUIRE`, et ce qui est risqué (`curl … | sh`, `eval`, `sudo`, `rm -rf /`, `chmod 777`, `dd`…) est marqué `# DANGER`. La liste est aussi affichée, et le code de sortie vaut 1 s'il reste quelque chose à relire.

### Variables prédéfinies

- `$env` : un record des variables d'environnement, par exemple `$env.HOME`.
- `$args` : la liste des arguments passés au script.
- `$script_dir` : le dossier du script (utile sous cron, qui démarre ailleurs) : `open $script_dir/conf.json`.
- `$vxs` : `{version, os, dry_run}` ; `if $vxs.dry_run { … }` adapte un script lancé avec `--dry-run`.
- `setenv NOM valeur` : comme `export` en bash, pour les programmes lancés ensuite (un script avec `needs` doit déclarer `env NOM`).

### Interpolation

`"$x"`, `"$x.champ"` et `"${x}"` insèrent une variable ; `"$( … )"` insère le résultat d'un calcul : `"Total : $($n * 2) fichiers"`, `"$(ls | length) éléments"`. Le résultat reste toujours une seule chaîne, jamais redécoupée. `\$` écrit un dollar.

### Calculs et comparaisons

- `7 / 2` vaut `3.5` (division exacte) ; `7 // 2` vaut `3` (division entière, arrondie vers le bas : `-7 // 2` = `-4`). `10mb / 2` reste une taille.
- Un décimal s'affiche toujours avec un point (`3.0`) et arrondi à 15 chiffres (`0.1 + 0.2` affiche `0.3`).
- Comparer deux types différents est une erreur (`"5" == 5` : convertissez avec `into int`), sauf avec `null` ; un entier se compare à un décimal.
- `if` donne une valeur : `let taille = if $f.size > 1gb { "gros" } else { "petit" }` ; `else if` enchaîne les cas.
- `x in [a, b]` : élément d'une liste (`where .ext in ["jpg", "png"]`), morceau d'un texte, clé d'un record.
- Un chemin se compare à un texte (`.path == "./a.txt"`, relatif au dossier courant) et a des champs : `name`, `stem`, `ext` (minuscules, sans point), `parent` ; une ligne de `ls` a aussi `.ext`, `.stem` et `.parent`.
- Élément d'une liste par sa position : `$l.0`, `$l.-1` (le dernier) ; `$l.9?` vaut `null` s'il n'existe pas, et `$conf.port? ?? 8080` donne une valeur par défaut.

### Littéraux

| Écriture | Type |
|---|---|
| `42`, `-3` | int |
| `1.5` | float |
| `10kb`, `2mb`, `1kib` | size (kb = 1000 octets, kib = 1024) |
| `500ms`, `30s`, `5min`, `2h`, `7d`, `1w` | duration |
| `now`, `now - 7d`, champ `modified` de `ls` | date (affichée en heure locale) |
| `~/docs`, `./a`, `/etc`, `..` | path (développé en chemin absolu) |
| `"texte"`, `'brut'`, mot nu dans les arguments | string |
| `true`, `false`, `null` | bool, nothing |
| `[1, 2]`, `{nom: "a", n: 1}` | list, record |

### Builtins

| Catégorie | Commandes |
|---|---|
| Données | `where <condition>` (`.champ` y désigne un champ), `each [nom] { … }`, `sort [.champ] [--desc]`, `select .champ…`, `first [n]`, `length`, `lines`, `trim`, `describe`, `from json`, `to json` |
| Fichiers (lecture) | `ls [chemin] [--all]`, `open fichier [--raw]` (un `.json` est décodé), `cd`, `pwd` |
| Fichiers (écriture, journalisés) | `mkdir chemin… [--parents]`, `rm chemin… [--recursive]`, `cp src dst [--recursive] [--force]`, `mv src dst [--force]`, `… \| save fichier [--append] [--force]` |
| Divers | `print`, `now`, `sleep durée`, `clear`/`cls`, `help`, `error`, `exit [code]`, `sandbox` (état du confinement) |

Règles de sécurité : rien n'est écrasé sans `--force`, `rm` refuse un dossier sans `--recursive`, et `/` ou le dossier personnel ne peuvent jamais être supprimés.

### Bibliothèque standard

Ces commandes ne touchent pas au système : elles ne demandent aucune permission. Tapez `help nom` pour le détail.

| Catégorie | Commandes | Exemple |
|---|---|---|
| Texte | `split`, `join`, `replace` (`--regex`), `upper`, `lower`, `contains`, `starts-with`, `ends-with`, `matches`, `find` | `"a,b" -> split ","` |
| Nombres | `sum`, `avg`, `min`, `max` (avec `.champ` facultatif), `round` | `ls . -> sum .size` |
| Listes | `reverse`, `uniq`, `last`, `skip`, `group-by .champ` | `ls . -> group-by .type` |
| Dates | `now`, `date "2026-03-01 14:30"`, `format-date "%d/%m/%Y"`, calculs `now - 7d` | `now -> format-date "%A %d"` |
| Conversions | `into int\|float\|string\|size\|duration\|date` | `"42" -> into int` |
| Formats | `from` / `to` `json`, `csv`, `tsv`, `toml`, `yaml` | `open ./ventes.csv -> sum .montant` |

`open` décode automatiquement les fichiers `.json`, `.csv`, `.tsv`, `.toml`, `.yaml` (`--raw` pour garder le texte), et `save` encode selon l'extension du fichier. Voir `examples/10_bibliotheque.vxs`.

### Web, base de données, archives, questions

| Commande | Exemple | Droits nécessaires |
|---|---|---|
| `http get\|post\|put\|patch\|delete URL [corps]` | `http get https://api.github.com/repos/rust-lang/rust -> select .stargazers_count` | `web api.github.com` (ou `net`) |
| `sqlite fichier.db "SQL avec ?" valeurs…` | `sqlite notes.db "SELECT * FROM notes WHERE auteur = ?" $nom` | `read` pour un SELECT, `write` sinon |
| `archive create\|extract\|list` | `archive create sauvegarde.tar.gz ./docs` | `read` sur les sources, `write` sur la destination |
| `input`, `confirm`, `choose` | `if (confirm "Continuer ?") { … }` | aucun |

- `http` décode le JSON. Un code 4xx/5xx est une erreur (rattrapable avec `try`) ; `--full` renvoie `{status, headers, body}`. Les requêtes qui modifient (POST, PUT…) sont journalisées et simulées en `--dry-run`.
- `sqlite` passe les valeurs en paramètres : pas d'injection SQL possible.
- `archive` gère .zip, .tar, .tar.gz. Une archive ne peut rien écrire hors du dossier d'extraction, les liens sont refusés et rien n'est écrasé sans `--force`.

Voir `examples/12_web_et_donnees.vxs`.

### Pipelines en flux

Les valeurs circulent **élément par élément** : une étape ne reçoit pas toute la liste d'un coup. La mémoire reste constante et le pipeline s'arrête dès qu'il a ce qu'il faut.

```vxs
open gros.log -> lines -> where ($it -> contains "ERROR") -> first 10   # s'arrête au 10e résultat
range 1 10000000000 -> where $it % 7 == 0 -> first 3                    # aucun tableau géant
ls ~ --recursive -> where .size > 1gb -> first 5                         # les dossiers sont lus au fur et à mesure
!journalctl -f -> lines -> where ($it -> contains "sshd")                # sortie lue en direct
for ligne in (open gros.csv -> where .montant > 1000) { … }              # un record à la fois
```

- **Produisent un flux** : `range`, `ls --recursive`, `open` d'un `.csv`/`.tsv`, `open fichier -> lines`, `!programme -> lines`.
- **Lisent un flux sans tout garder** : `where`, `each`, `first`, `length`, `sum`, la boucle `for … in ( … )`. Un programme externe dont on n'a plus besoin (`!yes -> lines -> first 3`) est arrêté.
- **Ont besoin de tout** : `sort`, `group-by`, `reverse`, `uniq`, etc. Elles reçoivent alors la liste complète, comme avant. Le résultat d'un pipeline est toujours le même qu'avec une liste.
- Les éléments ne sont calculés que si on en a besoin : dans `range 1 100 -> each { print $it } -> first 2`, seuls 1 et 2 sont affichés.
- À l'affichage, les valeurs simples (lignes de texte, nombres) sortent au fil de l'eau ; un tableau est affiché en entier pour aligner ses colonnes.

### En parallèle

`each --parallel` traite plusieurs éléments en même temps (un par cœur, ou `--parallel 4` pour en fixer le nombre) :

```
ls *.jpg -> each --parallel { !convert $it.name -resize 50% ("petit-" + $it.name) }
$sites -> each --parallel 8 url { http get $url --full -> select .status }
```

Les affichages et les résultats gardent l'ordre de la liste. La première erreur arrête les autres tâches. Une variable extérieure ne peut pas être modifiée dans le bloc : on renvoie une valeur à la place. Permissions, `--dry-run` et journal d'audit s'appliquent à chaque tâche.

### Programmes externes

- Leur sortie est capturée comme `string` quand elle est utilisée (`let`, `( … )`, `->`), sinon elle s'affiche directement.
- `-> lines` transforme ce texte en liste. Placé juste après un programme, il lit sa sortie ligne à ligne (flux), sans attendre qu'il se termine.
- Des programmes qui se suivent (`!seq 1 1000000 -> !grep 7 -> !wc -l`) sont reliés directement par des tubes du système. Les données circulent en continu, sans être gardées en mémoire. Si l'un d'eux échoue, c'est une erreur (comme `set -o pipefail` en bash).
- Dans le REPL, Tab complète les commandes (y compris après `->`), les chemins, les `$variables` et les `--options` des commandes intégrées.
- Conversion des valeurs passées en argument : un `path` devient un chemin absolu, un `size` un nombre d'octets. Une liste ou un record provoque une erreur.

## Permissions et confinement

```vxs
needs {
    read    ~/docs, ~/photos
    write   ~/backup
    run     git, gzip
    time    5min
}
```

| Permission | Effet |
|---|---|
| `read <chemin>, …` | lecture sous ces chemins |
| `write <chemin>, …` | lecture et écriture sous ces chemins |
| `run a, b` | programmes externes autorisés (`*` = tous) |
| `net` | réseau ouvert pour les programmes externes (fermé sinon) |
| `web site.com, …` | requêtes `http` vers ces sites seulement |
| `env A, B` | variables d'environnement transmises en plus du minimum (`*` = toutes) |
| `time 30s` | durée maximale du script ; au-delà, tout s'arrête (même dans un `try`) |
| `memory 512mb` | mémoire maximale de chaque programme externe (Linux et Windows) |
| `all` | tous les droits (`needs all`) |

**`needs` est facultatif.** Un petit script sans `needs` fonctionne comme en bash, avec tous les droits ; ses actions restent journalisées et `--dry-run` fonctionne. Dès qu'un script déclare `needs`, il n'a **que** ces droits. Pour VinX OS ou un serveur, le **mode strict** (`VXS_STRICT=1`) refuse tout script sans `needs`, y compris du code passé avec `vxs -c` ou envoyé sur l'entrée standard (le REPL tapé au clavier reste libre) ; `needs all` y reste possible, mais il est alors écrit noir sur blanc.

L'ancienne forme sur une ligne (`needs: fs.read ~/docs, proc.exec [git], net.none`) reste acceptée.

**Environnement filtré.** Dans un script, `$env` et les programmes externes ne voient que le minimum (`PATH`, `HOME`, `LANG`, `TERM`…) et les variables déclarées avec `env`. Un jeton secret dans votre session ne fuit donc pas vers un programme qui ne l'a pas demandé.

**`vxs check script.vxs`** analyse le script sans l'exécuter : variables inconnues, fonctions mal appelées, commandes introuvables, chemins ou programmes non couverts par `needs`. Il propose le bloc `needs` exact. `--json` donne le même résultat pour les éditeurs.

**Scripts de confiance.** `vxs trust script.vxs` enregistre l'empreinte SHA-256 du script. Ensuite, s'il est modifié, VXS refuse de l'exécuter. Avec `--require-trust` (ou `VXS_REQUIRE_TRUST=1`), seuls les scripts validés s'exécutent. `vxs trusted` les liste, `vxs untrust` en retire un.

La liste (`~/.local/state/vxs/trusted.json`) appartient à l'utilisateur : elle protège d'une modification par erreur ou par un autre compte, pas d'un script qui tourne avec vos droits complets (`needs all` ou sans `needs`) et qui pourrait y ajouter une empreinte. Sur un serveur, combinez-la avec `VXS_STRICT=1`, des scripts appartenant à root et non modifiables par l'utilisateur qui les lance.

Dans un script qui déclare `needs`, VXS vérifie lui-même ses commandes intégrées. Il confine en plus chaque programme externe avec **Landlock** :
- Lecture et exécution autorisées dans les dossiers système (`/usr`, `/etc`, `/lib`…).
- Lecture des chemins `read`, écriture des chemins `write`.
- Connexions TCP bloquées sauf avec `net`.

Et avec un filtre **seccomp** (Linux x86_64 et arm64) :
- Sans `net`, toute socket Internet est refusée, **UDP compris** (Landlock ne filtre que le TCP).
- Toujours interdits : `ptrace`, lecture de la mémoire d'autres processus, chargement de modules du noyau, `mount`, `bpf`, `io_uring`, `unshare`/`setns` (espaces de noms), changement de l'heure, `open_by_handle_at`… Le programme reçoit « opération non permise ».

**Sous Windows**, chaque programme externe d'un script avec `needs` est créé suspendu, placé dans un **Job Object**, puis relancé : il ne peut rien lancer avant d'être enfermé. Le Job applique `memory`, interdit l'accès au presse-papiers, aux paramètres système, à l'arrêt de la session et aux objets d'interface des autres programmes. Les fichiers et le réseau, eux, ne sont pas confinés par le noyau (le confinement AppContainer demanderait de réécrire le lancement des programmes sans la bibliothèque standard de Rust : il n'est pas fait).

`print (sandbox)` montre ce qui est actif (`filesystem`, `network`, `syscalls`, `job_object`). Sur un noyau sans Landlock ou sans seccomp, un avertissement s'affiche et seules les vérifications de VXS restent actives.

Le REPL, `-c` et les scripts sans `needs` ont tous les droits, mais tout y est journalisé.

## Annuler : `vxs undo`

`rm`, `mv`, `cp --force` et `save` passent par une **corbeille transactionnelle** : chaque exécution (un script, `vxs -c`, ou une ligne du REPL) a son propre dossier et son journal d'opérations.

```bash
vxs nettoyage.vxs        # supprime, déplace, réécrit des fichiers…
vxs undo --dry-run       # montre ce qui serait remis en place
vxs undo                 # montre ce qu'il va annuler, demande, puis annule
vxs undo --yes           # sans demander (scripts, cron)
vxs undo --list          # les exécutions gardées
```

- `rm` déplace l'élément dans la corbeille ; `save --force` et `cp --force` gardent l'ancien contenu (le fichier est réécrit sur place, ses droits sont conservés) ; `save --append` note la taille d'origine ; un fichier ou un dossier créé (`mkdir --parents` compris) est retiré par `undo` s'il n'a pas changé.
- `undo` annule **toute** l'exécution, y compris une sauvegarde qu'elle a créée. Chaque `undo` remonte d'une exécution : la confirmation montre laquelle (script, date, dossier).
- **Rien n'est écrasé** : si un fichier a été recréé ou modifié depuis, `undo` le laisse et le signale.
- Réglages : `VXS_TRASH_DAYS` (conservation, 7 jours), `VXS_TRASH_MAX` (taille, `1gb` ; un élément plus gros est supprimé définitivement, avec un avertissement), `VXS_TRASH_RUNS` (50 exécutions), `VXS_TRASH_DIR` (emplacement, par défaut `~/.local/state/vxs/trash`, `%LOCALAPPDATA%\vxs\trash` sous Windows), `VXS_UNDO=0` pour désactiver.
- Les programmes externes (`!rm`, `!git`…) ne passent pas par la corbeille : seules les commandes de VXS sont annulables.

## Secrets

```vxs
let jeton = (secret --env API_TOKEN)          # ou secret "…", secret --ask "Mot de passe ?"
http get https://api.exemple.com --headers {Authorization: "Bearer $jeton"}
!mysql -u admin --password $mdp
print $jeton                                  # ******
```

Une valeur de type `secret` n'est **jamais affichée** ni écrite dans le journal d'audit, un message d'erreur, une simulation `[DRY]` ou un fichier JSON : elle devient `******`. Un texte construit avec un secret (`"Bearer $jeton"`, `$a + $jeton`) est lui-même un secret. Les programmes externes et `http` reçoivent le vrai texte. `$s -> reveal` le donne à une commande qui attend du texte (il reste masqué à l'affichage). Un paramètre `def f(mdp: secret)` convertit un texte en secret.

Limites : la sortie d'un programme externe affichée directement dans le terminal n'est pas filtrée ; un secret de moins de 3 caractères n'est masqué que lorsqu'il est affiché seul ; un secret tapé en clair dans le REPL reste dans l'historique (préférez `--env` ou `--ask`).

## Journal d'audit

Le journal se trouve dans `$VXS_AUDIT_LOG`, sinon dans `~/.local/state/vxs/audit.log`. C'est un fichier JSON Lines, lisible par son seul propriétaire (mode 600). Il reçoit trois sortes d'entrées :
- `start`, écrite avant chaque action. Si elle ne peut pas être écrite, l'action est annulée.
- `end`, avec le résultat.
- `denied`, pour chaque refus de permission.

```bash
tail ~/.local/state/vxs/audit.log
```

```vxs
open ~/.local/state/vxs/audit.log -> lines -> first 3
```

## Architecture

```
src/
  lexer.rs        texte → jetons (mode tolérant pour la coloration)
  parser.rs       jetons → AST (descente récursive + Pratt)
  ast.rs          structures de l'arbre
  value.rs        valeurs typées, comparaison, affichage en tableau
  interpreter.rs  exécution (parcours de l'arbre), appels externes, dry-run
  vm.rs           machine virtuelle : bytecode des blocs each / where / for
  modules.rs      résolution de `use`, exécutables autonomes (vxs build)
  pkg.rs          modules installés : vxs add / install / remove, vxs.lock
  convert.rs      traduction bash → VXS (vxs convert)
  builtins.rs     commandes intégrées
  permissions.rs  needs, canonisation des chemins, vérifications
  sandbox.rs      confinement : Landlock + seccomp (Linux), Job Object (Windows)
  stream.rs       pipelines en flux (sources et étapes paresseuses, par lots)
  suggest.rs      suggestions « vouliez-vous dire … ? »
  complete.rs     complétion des champs après `.`
  history.rs      historique structuré (commande history)
  pager.rs        vue navigable des grands tableaux
  trash.rs        corbeille transactionnelle et vxs undo
  audit.rs        journal d'audit JSON Lines
  fsops.rs        builtins qui modifient des fichiers (mkdir, rm, cp…)
  highlight.rs    coloration syntaxique dynamique du REPL
  check.rs        vxs check : analyse statique et needs proposé
  trust.rs        scripts de confiance (empreintes SHA-256)
  help.rs         textes de la commande help
  ide.rs          vxs ide (ratatui)
  main.rs         CLI et REPL (rustyline)
editors/vscode/   extension VS Code
```

### Exécution : arbre et bytecode

Les blocs qui tournent en boucle (`each { … }`, `where …`, `for … { … }`)
sont traduits, à leur premier passage, en bytecode pour une petite machine
virtuelle à pile (`src/vm.rs`) :

- les variables du bloc (`$it`, les `let`) deviennent des **emplacements
  numérotés**, lus sans recherche par nom ;
- les calculs entiers simples (`($it * $it) % 7`, `$i < 10`…) sont faits
  directement sur des entiers machine ; au moindre cas particulier (valeur non
  entière, dépassement, division par zéro), le code général prend le relais,
  avec le même résultat ou le même message d'erreur ;
- un flux sans effet de bord (`range`, `each`/`where` qui ne touchent que
  leurs variables) circule **par lots** de 4096 éléments au lieu d'un par un.

Le bytecode est gardé dans l'arbre du script : chaque bloc n'est compilé
qu'une fois, même dans une fonction appelée des milliers de fois. Un bloc qui
contient autre chose qu'expressions, `let`, affectations et `if` (une commande,
un pipeline, `try`…) est simplement interprété comme avant. `VXS_VM=0`
désactive la machine virtuelle (pour comparer).

Pas de cache sur disque : analyser un script coûte ~2 µs par ligne (moins
d'une milliseconde pour un script courant), autant que relire et vérifier un
cache, et un fichier de cache modifiable ferait exécuter autre chose que le
script lu (et signé par `vxs trust`).

## Limites connues

- Les sockets Unix restent permises aux programmes confinés (Landlock et seccomp ne les filtrent pas par chemin).
- `fs.read` limite aussi la lecture des programmes externes, mais ceux-ci peuvent toujours lire les dossiers système (`/etc` compris).
- En `--dry-run`, une lecture qui dépend d'une écriture simulée échoue. Par exemple, `ls` d'un dossier dont la création a seulement été simulée.
- Sous Windows, dans `!a -> !b`, un programme qui écrit encore alors que le suivant a fini de lire est compté comme un échec.
- L'interpolation n'accepte que des variables.
- `http` n'utilise pas `NO_PROXY`.

## VinX OS (Debian / Ubuntu)

VXS est livré en paquet `.deb` (artefact `vxs-deb` de la CI) comme **shell optionnel** :

```bash
sudo dpkg -i vxs_amd64.deb
chsh -s /usr/bin/vxs        # l'adopter ; chsh -s /bin/bash pour revenir
```

L'invite VinX affiche `utilisateur@machine dossier (branche) ✗code durée ❯`. Elle se personnalise avec une fonction `prompt()` et `prompt-info`. Détails, comportement comme shell de connexion et limites : [VINX_OS.md](VINX_OS.md).

## Windows

**Pour essayer en deux clics** : téléchargez `VXS-Setup.exe` depuis la page
Releases, double-cliquez (aucun droit administrateur demandé), puis ouvrez
l'icône **VXS — éditeur**. L'éditeur s'ouvre sur un script de démonstration
(`Documents\VXS\demo.vxs`) : F5 l'exécute, F6 le simule, F1 affiche l'aide.
Les exemples sont copiés dans `Documents\VXS\exemples`. Le programme n'étant
pas encore signé, Windows peut afficher « Windows a protégé votre ordinateur » :
cliquez sur *Informations complémentaires*, puis *Exécuter quand même*.
La désinstallation se fait depuis *Paramètres → Applications*.

VXS fonctionne sous Windows 10 et 11, avec les différences suivantes :
- **Confinement partiel.** Landlock et seccomp n'existent que sous Linux. Les vérifications de `needs` faites par VXS s'appliquent toujours, et un programme externe est placé dans un Job Object (mémoire, interface), mais ses fichiers et son réseau ne sont pas confinés par le noyau. VXS l'indique par un avertissement.
- **Les chemins** peuvent s'écrire `C:\Users\ana`, `C:/Users/ana`, `.\script.vxs` ou `~\docs`.
- **Les commandes internes de `cmd.exe`** (`dir`, `echo`, `type`…) ne sont pas des programmes : utilisez les builtins de VXS (`ls`, `print`, `open`).
- Le journal et l'historique sont dans `%LOCALAPPDATA%\vxs\`.

## Licence

MIT OR Apache-2.0
