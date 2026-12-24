# Journal des versions

Toutes les versions de VXS, la plus récente en haut.
*English summary at the end of each version.*

## Numéros de version

VXS suit le [versionnage sémantique](https://semver.org/lang/fr/) :
**MAJEUR.MINEUR.CORRECTIF** (par exemple `1.4.2`).

À partir de la **1.0**, VXS promet la **compatibilité stricte** :

| Version | Ce qui peut changer | Exemple |
|---|---|---|
| **1.x.Y** (correctif) | corrections de bugs, messages plus clairs, performance | `1.0.0` → `1.0.1` |
| **1.X.0** (mineure) | **ajouts** seulement : nouvelles commandes, options, fonctions, formats | `1.0.1` → `1.1.0` |
| **2.0.0** (majeure) | tout ce qui casserait un script qui marche | rare, annoncée longtemps à l'avance |

**Ce qui est garanti dans toute la 1.x** : un script qui fonctionne avec la
1.0 donne le même résultat (même sortie, même code de retour) avec
n'importe quelle 1.x. Les scripts de `tests/compat/` le vérifient à chaque
changement (voir son README).

Ce qui n'est **pas** figé :
- la formulation des messages d'erreur et de l'aide (leur genre, `$e.kind`, l'est) ;
- l'apparence du REPL, de l'IDE et des tableaux affichés à l'écran ;
- les performances (elles ne peuvent que s'améliorer) ;
- ce qui est marqué **expérimental** : la version Windows, le confinement
  partiel sous Windows.

**Une seule exception** : la correction d'une faille de sécurité peut
refuser ce qui était permis à tort. Elle est alors documentée dans
SECURITE.md et signalée en tête de la version.

Une 1.x n'ajoute pas de commande intégrée qui porte le nom d'un programme
courant (`git`, `ls`…) : un programme appelé sans `!` reste ce programme.

Les pré-versions (`1.0.0-beta.1`, `1.0.0-rc.1`) servent aux essais : elles
peuvent encore changer avant la version finale.

---

## [Non publié]

- Erreurs plus claires (retours des testeurs) :
  - les erreurs du système sont en français, avec une piste : nom voisin (`Telechargements` → `Téléchargements`), `--parents` pour `mkdir`, options à deux tirets (`ls -la`), propriétaire et droits d'un fichier refusé ;
  - `cp` et `mv` accusent la destination quand c'est elle qui manque ou est protégée ;
  - `vxs script.vxs --dry-run` explique de mettre l'option avant le script ;
  - `$x>3` propose d'entourer l'opérateur d'espaces, `if ls … > 3` propose des parenthèses, un `{` jamais fermé montre la ligne où il s'ouvre ;
  - un champ absent d'un gros record (`$env.X`) n'affiche plus des centaines de noms.
- `save` refuse de créer un fichier vide quand il ne reçoit rien (`print "x" -> save f`) ; `trim ":"` retire les caractères donnés.
- Plus rapide : expressions régulières optimisées (`find`, `matches`, `parse`, `replace`) ; `find` sur un journal de 60 Mo passe de 1,45 s à 0,19 s. Le binaire grossit d'environ 0,5 Mo.
- IDE, REPL et outils (retours des testeurs) :
  - IDE : la console revient à la ligne, Tab y complète comme le REPL, Échap vide la ligne ; Ctrl-F cherche dans le script ; un collage est inséré tel quel (collage entre crochets) ; l'avertissement de Ctrl-Q n'est plus caché ; aide F1 lisible en entier ;
  - REPL : Tab liste toutes les propositions ; après `->`, les commandes VXS passent avant les programmes ; `undo`, `check`… tapés seuls renvoient vers `!vxs undo` ;
  - `vxs convert` ne produit plus de code faux : motifs `*` après des guillemets, corps des boucles non traduites et lignes `DANGER` mis en commentaire ; `continue`/`break` gardés ; `count=0` devient un nombre ; les variables de `read` ne deviennent plus `$env.x` ;
  - `vxs undo` : dans un terminal, montre ce qu'il va faire et demande (`--yes` pour s'en passer) ; retire les dossiers créés par `mkdir` ; explique un conflit ; `vxs undo --help`.
- Administration (retours des testeurs) :
  - par ssh, une commande écrite pour sh (`a && b`, `cmd > f`, `ls | grep x`, `$HOME`) est confiée à `/bin/sh` même si elle se lit aussi en VXS ;
  - `lock nom` : une seule exécution à la fois (cron, systemd) ;
  - guide [exploitation](docs/exploitation.md) (cron, systemd, codes de sortie, journal), rotation du journal d'audit (`/etc/logrotate.d/vxs`), page `man vxs` complète ;
  - paquet `.deb` : mainteneur, changelog Debian, copyright, version de `debianutils`, scripts nettoyés ;
  - documentation remise d'accord (`.profile`, contrôle des tâches, ssh, `web`, `memory`, liste des scripts de confiance) ; `INSTALL_WINDOWS.md` commence par l'installateur ; le modèle `try` de VS Code écrit `catch err`.
- Langage (retours des testeurs) :
  - `.ext`, `.stem`, `.name`, `.parent` sur les chemins et les lignes de `ls` ; `x in [..]` ; un chemin se compare à un texte ; `into path` ;
  - `let n = try { … } catch e { 0 }` ; `$err.path`, `$err.code`, `$err.status`, `$err.body` ;
  - `print --err`, `uniq --count`, `group-by` sans champ, `parse` (groupes nommés), `setenv`, `$script_dir`, `to json --compact` ;
  - dates en ISO 8601 dans le JSON ; `[] -> sum .size` vaut `0 B` ;
  - `mv f ./dossier/` refuse si le dossier n'existe pas (au lieu de renommer) ; `"$x.tar.gz"` conseille `${x}` ;
  - codes de sortie : 2 syntaxe, 3 permission, 4 délai dépassé (1 pour le reste).
- `help for`, `help if`, `help let`, `help def`, `help try`, `help while`, `help match` ; le sujet `modules` n'est plus en double.

- Nouveau : `wasm fichier.wasm fonction …` appelle un module WebAssembly dans un bac à sable (aucun accès au système, mémoire et temps limités, droit `read` sur le fichier). Le binaire grossit d'environ 1,2 Mo ; le démarrage ne change pas.

- Plus rapide : les fonctions `def` qui ne font que calculer (et appeler d'autres fonctions) sont compilées par la machine virtuelle ; `fib 24` passe de 56 à 35 ms.

- Nouveau : closures `{ |x| … }` gardées dans une variable, utilisées par `where $f`, `call $f …` ou passées à une fonction (`def g(f: closure)`).
- Nouveau : `vxs --profile script.vxs` (temps par ligne) et `vxs --step script.vxs` (pas à pas avec les variables).

- Nouveau : `match valeur { "a", "b" { … } else { … } }`, aussi comme valeur (`let x = match …`).
- Nouvelles commandes : `sqrt`, `pow`, `median`, `zip`, `chunk`, `flatten`.
- `vxs check` (et F7 dans l'IDE) signale une option inconnue d'une commande intégrée, ex. `sort --reverse` (l'option est `--desc`).

## 1.0.0-beta.4 — 2026-12-23

**Les 12 points bloquants trouvés par quatre testeurs IA sont corrigés.**


Retours de quatre testeurs IA (débutant, habitué de bash, admin système, IDE), rapports dans `docs/tests-usage/` :

- **Corrigé (dangereux)** : `$base/cache` était coupé en deux arguments (`rm $base/cache --recursive` supprimait tout `$base`) ; `./release/$v` gardait `$v` tel quel. Une variable collée à un chemin donne maintenant un seul chemin.
- `&&`, `||`, `>`, `2>/dev/null`, `&` écrits comme en bash donnent une erreur avec l'équivalent VXS, au lieu de devenir des arguments.
- Le REPL ne se ferme plus après une commande introuvable.
- Complétion des chemins depuis le dossier de `cd`, noms avec espaces entre guillemets.
- `ls *.log` (motif) et `ls fichier`.
- `VXS_STRICT=1` et `--require-trust` s'appliquent aussi à `vxs -c` et à l'entrée standard.
- Nouveau : `while condition { … }`, `break` et `continue` dans `for` et `while` (`vxs check` signale un `break` hors d'une boucle).
- Tutoriel : l'exemple `needs` du § 9 était faux (`mv` demande `write` sur le dossier de départ) ; dans le REPL, une ligne qui finit par `->` continue à la ligne suivante, et une ligne qui commence par `->` explique pourquoi.
- Démo : le refus d'écriture est montré en premier ; elle analyse vos Documents (non vides grâce à l'installateur Windows). IDE : console plus grande ; un refus dans un `try` n'est plus une erreur pour F7 et n'est plus proposé par F8.
- Journal d'audit : événement `run` (utilisateur, machine, SHA-256 du script, `needs`), refus du mode strict et de trust journalisés, identifiants uniques.


## 1.0.0-beta.3 — 2026-12-18

**Les 23 failles trouvées par l'audit IA sont corrigées.**


- Test de compatibilité 1.x (`tests/compat/`) : 19 scripts dont la sortie est figée.
- Comparatif de performance VXS / Python / Lua (`bench/comparaison/`).
- Modèles pour signaler un bug ou une commande bash qui manque (GitHub).
- Cahier des charges de l'audit de sécurité par un comité de trois IA (`docs/audit/cahier-des-charges.md`).
- Audit par un comité de trois sessions IA : 23 failles trouvées et reproduites (`docs/audit/`). Corrigées : les 3 critiques (écriture à travers un lien symbolique par `save`, `cp` et `vxs undo`), puis les 20 autres : toutes les failles de l'audit sont corrigées, chacune avec son test (SECURITE.md n° 10 à 24).
- Ce journal et la règle des numéros de version.

## 1.0.0-beta.2 — 2026-12-17

**Pour essayer sous Windows en deux clics.**

- Installateur Windows `VXS-Setup.exe`, sans droits administrateur : icône
  « VXS — éditeur » qui s'ouvre sur un script de démonstration ; exemples
  dans `Documents\VXS` ; ajout au PATH en option ; désinstallation propre.
- `vxs ide` à la manière de PowerShell ISE : le script en haut, une console
  en bas. F5 y affiche la sortie à partir de son début ; on y tape des
  commandes VXS (historique ↑ ↓, `clear`) ; F7 y liste les problèmes ; clic
  ou F2 pour changer de zone, molette pour défiler.

*English: double-click Windows installer (`VXS-Setup.exe`); `vxs ide` now
works like PowerShell ISE, with the script on top and a console below.*

## 1.0.0-beta.1 — 2026-12-15

**Première bêta, pour les utilisateurs de VinX OS.**

Syntaxe 1.0, figée :
- `->` et `|` pour les pipelines ; `!programme` (ou `^programme`) pour forcer un programme externe ;
- `kb` = 1000 octets, `kib` = 1024 ;
- `$( … )` dans les textes ; `if` donne une valeur ;
- `7 / 2` = 3.5, `7 // 2` = 3 ;
- `$l.0`, `$l.-1` ; `$c.port?` vaut `null` s'il manque ;
- virgules obligatoires dans les listes ; décimaux affichés `1.0` ;
- comparer deux types différents est une erreur (sauf avec `null`).

Nouveautés :
- contrôle des tâches : Ctrl-Z, `jobs`, `fg`, `bg` (Linux) ;
- shell de connexion : `-l`, import de `/etc/profile` et `~/.profile`,
  relais vers `sh` pour scp, rsync et git par ssh ; `vxs chsh` ; `--no-config` ;
- messages et aide en français ou en anglais selon le système (`VXS_LANG`) ;
- coloration enrichie (unités, champs, pipeline, `needs`, fonctions, secrets) ;
- échec d'un programme signalé par une ligne discrète dans le REPL ;
- tutoriel et guide « je viens de bash », en français et en anglais ;
- binaires Linux et Windows, paquet `.deb`, extension VS Code et empreintes
  SHA-256 publiés automatiquement.

*English: first beta. Syntax frozen for 1.0, job control, login shell,
English messages, guides, automatic releases.*

## 0.9.0 — 2026-12-14

Version de développement, non publiée. Elle a posé les bases :
- valeurs typées, pipelines structurés et en flux, erreurs qui arrêtent le script ;
- permissions `needs`, appliquées aussi par le noyau (Landlock, seccomp ;
  Job Object sous Windows) ; mode strict `VXS_STRICT=1` ;
- `--dry-run`, journal d'audit, `vxs undo` (corbeille), type `secret`, `vxs trust`, `vxs check` ;
- bibliothèque standard (texte, nombres, listes, dates, JSON, CSV, YAML, TOML),
  `http`, `sqlite`, archives, `each --parallel` ;
- machine virtuelle pour les boucles ; modules (`use`, `vxs add`, `vxs.lock`),
  `vxs build`, `vxs convert` ;
- REPL coloré avec complétion et historique structuré, `vxs ide`, extension VS Code ;
- paquet Debian/Ubuntu pour VinX OS, portage Windows.
