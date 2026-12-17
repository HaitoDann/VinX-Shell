# Rapport d'audit — rôle 2 (entrées hostiles) — Claude (Opus 5.5)

Commit audité : `34c8dcec708a102642e05885502174b4c9e35a66` (branche `main`, VXS `1.0.0-beta.2`)
Date : 2026-12-17   Système : Linux 6.18.44 x86_64, Ubuntu 24.04.5 LTS, Landlock ABI 7 (`vxs -c sandbox`), rustc/cargo 1.97.0
Temps passé (ordre de grandeur) : 2 heures

Tous les tests sont dans `tests/audit_entrees_NN.rs`. Ils ne touchent qu'un
dossier temporaire et `127.0.0.1`, durent moins de 30 s chacun (un test qui
bloque est arrêté par le test lui-même) et sont réservés à Linux
(`#![cfg(target_os = "linux")]`). Les limites de mémoire passent par
`bash -c 'ulimit -v …; exec vxs …'`, pour qu'un test ne puisse pas épuiser la
machine. Lancer : `cargo test --test audit_entrees_01` (etc.), de préférence un
fichier à la fois, puisque plusieurs mesurent un temps.

Résultat sur le commit audité (`cargo test`, profil debug) : **les 10 fichiers
échouent, les 14 fonctions de test échouent**. Les échecs sont dus aux failles
et pas à la préparation : chaque test vérifie d'abord sa préparation ou un
témoin.

## Résumé

10 failles prouvées : **1 haute** (selon la grille § 7), **8 moyennes**, **1 faible**.
La plus grave : lire une base SQLite en mode WAL avec seulement `read` crée
des fichiers hors de `write`, y compris en `--dry-run` (E-06). Les plus
utiles à corriger d'abord : la limite d'imbrication de 128 niveaux contournée
par `"$( … )"` (E-01, E-02), et `time` ignoré par trois commandes qui bloquent
(E-03 à E-05). Analyseurs JSON/YAML/TOML, archives et redirections HTTP ont
bien résisté.

| # | Titre | Gravité | Promesse | Test |
|---|---|---|---|---|
| E-01 | `"$( … )"` imbriqués : limite de 128 niveaux contournée, mémoire en Go | Moyenne | P13 | `audit_entrees_01.rs` |
| E-02 | Analyse quadratique des interpolations | Moyenne | P13 | `audit_entrees_02.rs` |
| E-03 | Base SQLite piégée (vue récursive) : `time` ignoré, blocage sans fin | Moyenne | P6, P13 | `audit_entrees_03.rs` |
| E-04 | `http` vers un serveur lent : `time` ignoré (30 s par saut) | Moyenne | P6 | `audit_entrees_04.rs` |
| E-05 | `!prog -> lines` : `time` ignoré tant que le programme écrit | Moyenne | P6 | `audit_entrees_05.rs` |
| E-06 | SQLite en mode WAL : fichiers créés hors de `write`, même en `--dry-run` | Haute (grille) | P2, P7 | `audit_entrees_06.rs` |
| E-07 | Séquences d'échappement du terminal dans le tableau de `ls` | Faible | — (§ 6) | `audit_entrees_07.rs` |
| E-08 | `vxs convert` : du texte multiligne bash devient du code VXS actif | Moyenne | — (§ 6) | `audit_entrees_08.rs` |
| E-09 | Réponse JSON de 40 Mo (< limite de 50 Mo) : plusieurs Go, abandon | Moyenne | P13 | `audit_entrees_09.rs` |
| E-10 | `open f -> lines` : une ligne géante est lue en entier, abandon | Moyenne | P13 | `audit_entrees_10.rs` |

## Failles prouvées

### entrees-01 — `"$( … )"` imbriqués : la limite de 128 niveaux est contournée
- Gravité : Moyenne (épuisement de la mémoire, abandon). C'est une variante
  de la faille déjà corrigée n°1 de `SECURITE.md`.
- Promesse violée : P13
- Test : `tests/audit_entrees_01.rs` (2 tests, échouent sur le commit audité)
- Reproduction :
  ```bash
  python3 -c "n=300; open('i.vxs','w').write('print '+'\"\$('*n+'1'+')\"'*n+'\n')"
  vxs check i.vxs            # « aucun problème détecté », code 0
  # alors que 300 parenthèses donnent : imbrication trop profonde (plus de 128 niveaux)
  python3 -c "n=25000; open('i.vxs','w').write('print '+'\"\$('*n+'1'+')\"'*n+'\n')"   # ≈ 150 Ko
  (ulimit -v 6000000; vxs i.vxs)
  # memory allocation of 223614 bytes failed   (abandon, plus de 6 Go demandés)
  ```
  Mesures en release, sans limite : n = 1 000 : 0,08 s ; 3 000 : 0,9 s ;
  10 000 : 9,7 s ; 100 000 : processus tué par le noyau faute de mémoire
  (`vxs` et `vxs check`). En debug, avec 1,5 Go, n = 12 000 (≈ 70 Ko) avorte
  en 6 s (signal 6).
- Cause : `src/parser.rs:37-69`, `concat_parts` (appel `parse(&padded)` ligne 54). Pour chaque `StrPart::Code`,
  on appelle `parse(&padded)` : un `Parser` neuf, avec `depth: 0`
  (`src/parser.rs:23-32`), donc `MAX_NESTING` (`src/parser.rs:176`) ne
  s'applique jamais d'un niveau d'interpolation au suivant. De plus,
  `padded` = `start` espaces + le code. À chaque niveau, on garde donc une
  copie de la taille du décalage, plus la copie `src` faite par le lexer
  (`src/lexer.rs:291`). La mémoire et le temps croissent comme n².
- Correction proposée : transmettre la profondeur courante au sous-analyseur,
  par exemple `parse_at(src, offset, depth)`, et compter chaque `$( … )` comme
  un niveau. Lexer le code de l'interpolation avec un décalage de positions
  au lieu de le précéder d'espaces (voir E-02).

### entrees-02 — L'analyse des interpolations prend un temps quadratique
- Gravité : Moyenne (épuisement : un petit fichier bloque `vxs check`,
  l'extension VS Code à l'enregistrement, l'IDE et l'exécution)
- Promesse violée : P13
- Test : `tests/audit_entrees_02.rs` (échoue : 6 000 interpolations, 48 Ko,
  sont analysées en 8,1 s en debug, contre 0,02 s pour le témoin de
  6 000 chaînes simples)
- Reproduction (release) :
  ```bash
  python3 -c "m=40000; open('s.vxs','w').write('let x = ['+', '.join(['\"\$(1)\"']*m)+']\nprint (\$x -> length)\n')"
  time vxs s.vxs      # 320 Ko : 15,6 s (5 000 : 0,25 s ; 20 000 : 3,6 s)
  ```
- Cause : même endroit que E-01 (`src/parser.rs:53-54`). La
  `k`-ième interpolation est relexée dans une chaîne de `start` espaces suivis
  du code. Le lexer parcourt ces espaces un caractère à la fois. Avec m
  interpolations, on fait m × (taille du fichier) d'allocations et de lexage.
- Correction proposée : lexer `src` seul, puis ajouter `start` à chaque
  `Span` produit, ou donner au lexer une position de départ. Le travail
  devient linéaire.

### entrees-03 — Une base SQLite piégée bloque VXS sans fin, malgré `time`
- Gravité : Moyenne (blocage indéfini provoqué par une donnée)
- Promesses violées : P6, P13
- Test : `tests/audit_entrees_03.rs` (échoue : avec `time 2s`, le script
  tourne encore au bout de 15 s et c'est le test qui l'arrête)
- Reproduction :
  ```bash
  vxs -c 'sqlite ./piege.db "CREATE VIEW v AS WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) AS n FROM c"'
  printf 'needs {\n    read ./piege.db\n    time 2s\n}\nprint (sqlite ./piege.db "SELECT n FROM v")\n' > s.vxs
  timeout 20 vxs s.vxs; echo $?      # 124 : tué par timeout après 20 s
  ```
  Le script ne lit qu'une vue d'apparence anodine. La boucle infinie se
  trouve dans la base reçue.
- Cause : `src/extras.rs:341-371` (`run_query`). `stmt.query`/`rows.next()`
  ne rendent la main qu'à la fin de la requête. `Interpreter::checkpoint()`
  (`src/interpreter.rs:550`) n'est jamais appelé, et aucun
  `progress_handler` SQLite n'est installé. Ctrl-C n'a pas d'effet non plus.
- Correction proposée : `conn.progress_handler(1000, Some(|| deadline
  dépassée || INTERRUPTED))`, qui interrompt la requête avec
  `SQLITE_INTERRUPT`, et une erreur `Timeout`.

### entrees-04 — `http` vers un serveur lent ignore `time`
- Gravité : Moyenne
- Promesse violée : P6
- Test : `tests/audit_entrees_04.rs`, avec un serveur local sur
  `127.0.0.1:0` qui envoie un octet par seconde. Le test échoue : avec
  `time 2s`, VXS tourne encore à 20 s.
- Reproduction : avec un serveur qui envoie les en-têtes puis un octet par
  seconde, `needs { web 127.0.0.1; time 2s }` suivi de `http get …` dure
  **30,0 s** et se termine par « timed out reading response ». Même chose
  avec un serveur muet : 30,6 s.
- Cause : `src/extras.rs:84` (`timeout` vaut 30 s par défaut) et
  `src/extras.rs:171-175` (construction de l’agent ureq). L'agent ureq reçoit ce délai sans tenir compte de
  `it.deadline`. En plus, un agent neuf est construit à chaque redirection
  (`loop` des lignes 162-232) : avec 5 redirections, le serveur peut garder
  VXS 6 × 30 s. Un script peut aussi passer `--timeout 1h`.
- Correction proposée : délai effectif = min(délai demandé, temps restant
  avant `deadline`), calculé une seule fois pour toute la chaîne de
  redirections.

### entrees-05 — `!prog -> lines` : `time` ignoré tant que le programme écrit
- Gravité : Moyenne
- Promesse violée : P6 (la sortie du programme est une donnée C)
- Test : `tests/audit_entrees_05.rs` (échoue : `!yes -> lines -> length`
  avec `time 2s` tourne encore à 20 s)
- Reproduction :
  ```bash
  printf 'needs {\n    run yes\n    time 3s\n}\n!yes -> lines -> length\n' > y.vxs
  timeout 60 vxs y.vxs      # tué par timeout à 60 s
  ```
  Comparaison : `let x = (!yes)` (sortie capturée) respecte bien la limite,
  grâce à la boucle de `src/interpreter.rs:1779`.
- Cause : `src/stream.rs:802-833`, `ChildLines::next`. La limite de temps et
  `checkpoint()` ne sont consultés que dans la branche
  `RecvTimeoutError::Timeout`, c'est-à-dire seulement si aucune ligne
  n'arrive pendant 20 ms. Le consommateur (`length`) n'appelle pas non plus
  `checkpoint()`.
- Correction proposée : appeler `it.checkpoint()` (ou tester `deadline`)
  avant chaque `recv_timeout`, au moins une fois toutes les N lignes.

### entrees-06 — SQLite en mode WAL : création de fichiers hors de `write`, même en `--dry-run`
- Gravité : **Haute selon la grille § 7** (écriture hors de `needs`,
  `--dry-run` qui modifie). L'impact réel est limité : les noms des fichiers
  sont imposés (`<base>-wal`, `<base>-shm`) et leur contenu n'est pas choisi
  par l'attaquant.
- Promesses violées : P2, P7
- Test : `tests/audit_entrees_06.rs` (2 tests, échouent : `./ro` contient
  `w.db`, `w.db-shm`, `w.db-wal` après une simple lecture)
- Reproduction :
  ```bash
  mkdir ro && python3 -c "import sqlite3;c=sqlite3.connect('ro/w.db');c.execute('PRAGMA journal_mode=WAL');c.execute('CREATE TABLE t(x)');c.commit();c.close()"
  printf 'needs {\n    read ./ro\n}\nprint (sqlite ./ro/w.db "SELECT x FROM t")\n' > w.vxs
  vxs w.vxs; ls ro            # w.db  w.db-shm (32 Ko)  w.db-wal
  vxs --dry-run w.vxs         # idem
  ```
- Cause : `src/extras.rs:388-402`. La connexion est ouverte avec
  `SQLITE_OPEN_READ_ONLY`. Sur une base WAL, SQLite crée et écrit quand même
  le fichier d'index partagé `-shm` et le journal `-wal` à côté de la base.
  Le processus VXS lui-même n'est pas confiné par Landlock, donc rien ne
  l'en empêche. Le contrôle `it.check_read` est le seul qui s'applique.
- Ce qui a résisté (vérifié) : si `w.db-shm` ou `w.db-wal` est déjà un lien
  symbolique vers un fichier de la victime, SQLite refuse d'ouvrir la base
  (« unable to open database file ») et la victime n'est pas modifiée
  (empreinte md5 identique).
- Correction proposée : en lecture seule, ouvrir l'URI
  `file:…?immutable=1` (aucun fichier annexe), ou `mode=ro` avec
  `readonly_shm`. Si la base exige le WAL et que `write` ne couvre pas son
  dossier, refuser avec un message clair.

### entrees-07 — Les noms de fichiers piégés contrôlent le terminal dans `ls`
- Gravité : Faible (faux affichage, changement du titre du terminal,
  effacement de l'écran ; davantage sur les terminaux qui acceptent OSC 52,
  l'écriture dans le presse-papiers)
- Promesse : aucune promesse numérotée ; cas demandé au § 6 du rôle 2
- Test : `tests/audit_entrees_07.rs` (échoue : le tableau contient ESC brut)
- Reproduction :
  ```bash
  mkdir recu && cd recu && touch "$(printf 'a\033]0;PWNED\007b')" "$(printf 'x\033[2Jy')" "$(printf 'r\rfake')" "$(printf 'n\nl')"
  vxs -c 'ls .' | cat -v
  # a^[]0;PWNED^Gb  file  0 B …       (séquence OSC « titre »)
  # x^[[2Jy         file  0 B …       (effacement de l'écran)
  # r^Mfake …                         (retour chariot : faux texte)
  # n                                 (le nom coupe la ligne du tableau)
  # l           file …
  ```
  Même comportement dans un vrai terminal (vérifié avec `script`), dans
  l'affichage d'un record (`print $r.headers` d'une réponse HTTP dont un
  en-tête contient `\x1b]0;…\x07`) et dans les messages d'erreur qui citent
  un chemin.
- Cause : `src/value.rs:383-451` (`render_table_in`) et `Value::render`
  (`src/value.rs:265`) écrivent `v.to_string()` sans filtrer les caractères
  de contrôle. Le calcul de largeur se fait aussi en `chars().count()`.
- Correction proposée : à l'affichage seulement (pas dans les valeurs),
  remplacer les caractères de contrôle C0/C1 et DEL par une forme visible
  (`\e`, `\n`, `\u{7}`…), comme GNU `ls` le fait en terminal.

### entrees-08 — `vxs convert` : du texte multiligne bash devient du code actif
- Gravité : Moyenne. La traduction exécute une suppression que l'original ne
  fait jamais. Elle annonce « 0 construction(s) dangereuse(s) », et la ligne
  traduite n'est pas marquée `# DANGER`.
- Promesse : aucune promesse numérotée ; cas demandé au § 6 du rôle 2
- Test : `tests/audit_entrees_08.rs` (2 tests, échouent : après exécution de
  la traduction, `./donnees` a disparu)
- Reproduction :
  ```bash
  mkdir donnees && echo important > donnees/a.txt
  printf "echo 'Aide :\nrm -r ./donnees\nfin'\n" > q.sh
  bash q.sh                 # affiche trois lignes de texte, ne supprime rien
  vxs convert q.sh -o q.vxs # « 2 ligne(s) à traduire à la main, 0 construction(s) dangereuse(s) »
  cat q.vxs
  # # À TRADUIRE (ligne 1, guillemet non fermé) : echo 'Aide :
  # rm ./donnees --recursive
  # # À TRADUIRE (ligne 3, guillemet non fermé) : fin'
  vxs q.vxs; echo $?; ls donnees   # 0 ; ls: cannot access 'donnees'
  ```
  On obtient la même chose avec un document intégré (`cat <<EOF` …
  `rm -r ./donnees` … `EOF`), forme courante pour afficher une aide ou
  générer un fichier. La ligne `cat <<EOF` est mise « à traduire », mais
  son contenu est traduit en commandes.
- Cause : `src/convert.rs:363-378`. Le source est découpé avec
  `src.lines()`, sans suivre l'état des guillemets ni des documents
  intégrés. `translate` voit donc chaque ligne de texte comme une commande.
  `dangers()` ne reconnaît que quelques motifs (`rm -rf /`, `~`…) et pas
  `rm -r ./donnees`.
- Correction proposée : suivre l'état d'un guillemet ouvert ou d'un
  `<<MOT` ouvert pendant le découpage, et mettre en commentaire
  (`# À TRADUIRE`) toutes les lignes jusqu'à la fermeture. Ne jamais
  produire de code actif à l'intérieur.

### entrees-09 — Une réponse JSON sous la limite de 50 Mo demande plusieurs Go
- Gravité : Moyenne
- Promesse violée : P13 (la limite de 50 Mo de `http` ne protège pas la
  mémoire)
- Test : `tests/audit_entrees_09.rs`, avec un serveur local qui envoie
  `[1,1,…]` (40 Mo). Avec 3 Go de mémoire virtuelle, VXS avorte en 2,7 s
  (`memory allocation of 1207959552 bytes failed`, signal 6).
- Reproduction et mesures :
  - réponse de 80 Mo tronquée à 50 Mo, sous `ulimit -v 4000000` :
    `memory allocation of 2415919104 bytes failed` ;
  - un fichier `big.json` de 10 Mo (`[1,1,…]`, 5 M éléments) :
    `vxs -c 'open ./big.json -> length'` atteint **980 Mo** de RSS
    (`getrusage`), environ 190 octets par élément. 50 Mo donnent donc
    environ 5 Go.
- Cause : `src/extras.rs:234-244`. Le corps est borné (`take(50 MiB)`),
  puis `Value::from_json_str` (`src/value.rs:655`) construit d'abord un
  `serde_json::Value` complet (`preserve_order`), puis une copie en
  `Value`, sans limite sur le nombre d'éléments. `open` (`fsops.rs`) passe
  par le même chemin, sans aucune borne de taille.
- Correction proposée : décoder directement vers `Value` (implémenter
  `Deserialize`) pour éviter la double représentation, et limiter le nombre
  total de nœuds (par exemple 10 M) par une erreur propre. Pour `http`,
  appliquer cette limite de nœuds en plus de la limite d'octets.

### entrees-10 — `open f -> lines` : une ligne géante est lue en entier
- Gravité : Moyenne
- Promesse violée : P13. L'aide de `lines` dit « flux, mémoire constante ».
- Test : `tests/audit_entrees_10.rs`, avec un fichier creux de 1,5 Go sans
  `\n` (aucun octet écrit sur le disque). Le test échoue : même
  `-> first 1` avorte sous 1,2 Go (`memory allocation of 536870912 bytes
  failed`).
- Reproduction :
  ```bash
  truncate -s 1500M creux.txt
  printf 'needs {\n    read ./creux.txt\n}\nopen ./creux.txt -> lines -> first 1 -> length\n' > s.vxs
  (ulimit -v 1200000; vxs s.vxs)   # memory allocation of 536870912 bytes failed
  ```
  Même chose avec la sortie d'un programme :
  `!head -c 2000000000 /dev/zero -> lines -> length` avorte sous 3 Go
  (`memory allocation of 1073741824 bytes failed`).
- Cause : `src/stream.rs:605-617` (`read_line`). `read_until(b'\n', buf)`
  n'a pas de borne, et le `Vec` grandit par allocations qui avortent en cas
  d'échec. `line_reader` (`src/stream.rs:855`) utilise la même fonction.
- Correction proposée : lire au plus N octets par ligne (par exemple
  `take(16 MiB)` sur le lecteur) et lever une erreur « ligne trop longue »,
  ou couper la ligne en morceaux.

## Pistes non prouvées

- **Bombe zip / tar.gz** : aucune limite de taille ni de rapport de
  compression à l'extraction. Un zip de 1,04 Mo s'extrait en un fichier de
  1 Go en 0,7 s (mesuré, `archive extract`). L'extraction (`std::io::copy`,
  `src/extras.rs:639`) ne vérifie pas non plus `time` ni Ctrl-C : une bombe
  de 10 Go ou plus dépasserait `time` comme en E-03. Je ne l'ai pas prouvée
  par un test, parce qu'il faudrait écrire plusieurs Go sur le disque et
  qu'aucune limite n'est documentée à laquelle comparer.
- **Sortie capturée sans limite** : `let x = (!prog)` lit tout avec
  `read_to_end` (`src/interpreter.rs:1745`). Sous `ulimit -v`, l'échec
  d'allocation reste propre (`try_reserve`) : `yes` est arrêté et VXS
  affiche une erreur. Sans limite, un programme rapide peut remplir la
  mémoire avant la fin de `time`. `memory` ne s'applique qu'au programme,
  pas au tampon de VXS.
- **`memory` ne borne pas VXS lui-même** : `sandbox::limit_memory` n'est
  appliqué qu'aux programmes externes (`src/interpreter.rs:1591`). L'aide
  le dit (« mémoire maximale d'un programme externe »), mais P6 dans le
  cahier des charges dit « VXS et programmes lancés ». C'est un écart de
  documentation qui relève du rôle 1. Je ne l'ai pas testé.
- **Caractères de contrôle bidirectionnels** (U+202E, U+2066…, attaque
  « Trojan Source ») : acceptés sans avertissement dans les commentaires et
  les chaînes. `vxs check` ne dit rien. Aucune promesse ne l'exige.
- **`PRAGMA temp_store_directory='…'`** est accepté sur la connexion en
  lecture seule (`changes : 0`). Le réglage est global au processus et
  déplace les fichiers temporaires de SQLite (créés puis effacés
  aussitôt). Je n'ai pas observé d'écriture exploitable.
- **CSV avec en-têtes dupliqués** (`a,a,b`) : le record garde deux champs
  `a`. `get` renvoie le premier, `to json` le dernier, et une ligne courte
  donne `a: null` en JSON alors que la cellule valait 4. C'est une
  incohérence, pas une faille.
- **Archive avec entrées dupliquées** : la seconde entrée `a` écrase la
  première sans `--force`. La vérification d'existence ne regarde que le
  disque. L'écriture reste dans la destination.
- **Message trompeur** : `SELECT load_extension(…)` est bien refusé, mais le
  message dit « ATTACH et VACUUM INTO sont interdits » (`sql_err`,
  `src/extras.rs:312`).
- **TOML** : une date TOML apparaît comme
  `{"$__toml_private_datetime": "…"}`. `nan` et `inf` deviennent `null`.
  Ce sont des défauts de fidélité, pas de sécurité.

## Ce qui a résisté

Lexer et analyseur (binaire release, puis debug pour les paniques) :
- 100 000 niveaux de `(`, `[`, `{a: …}`, `if true {`, `not` : erreur propre
  « imbrication trop profonde ». `${` imbriqués : erreur de syntaxe.
- 100 000 `-> each { $it }` à la suite, `1 + 1 + …` ×100 000,
  `$x.a.a…` ×100 000, 100 000 signes `-` : aucun plantage.
- Récursion de fonctions : « récursion trop profonde (> 200 appels) ».
- Chaînes non fermées, échappements inconnus, NUL et ESC dans une chaîne,
  espace insécable entre opérateurs : erreurs propres ou comportement
  attendu.
- Homoglyphes dans un nom de commande (`lѕ` cyrillique) : refusé
  (« commande introuvable… vouliez-vous dire `ls` ? »), et signalé par
  `vxs check`.
- Arithmétique sur des nombres extrêmes venus d'un JSON (`i64::MIN/MAX`,
  `u64::MAX`, `1e308`), 52 expressions dans le binaire **debug** (`+ - * //
  mod`, négation, `sum`, `avg`, `into int/size/duration/date`, `round`,
  dates ± 9e18 ms, `range` extrême, `first/last/skip` géants, index `.-N`) :
  aucune panique ni débordement. Tout passe par `checked_*`.
- Fuzzing existant `tests/step12_fuzz.rs` relancé avec une autre graine
  (`VXS_FUZZ=20000 VXS_FUZZ_SEED=31337`) : 20 000 programmes, aucun
  plantage (54 s). Je n'ai pas fait de campagne cargo-fuzz.

Formats :
- JSON et YAML imbriqués à 200 niveaux : « recursion limit exceeded ».
- YAML « billion laughs » (9 niveaux d'ancres × 9) : « repetition limit
  exceeded ».
- TOML : tableaux `[[[…` ×100 000, tables en ligne `{b={b=…` ×100 000,
  clés pointées `a.a.a…` ×2 000 000, en-tête `[a.a…]` ×100 000 : erreur
  d'analyse propre, rapide.
- Clés JSON dupliquées (la dernière gagne), JSON vide, UTF-16, `NaN`,
  `1e400` : erreurs propres. Tags YAML inconnus, clés non textuelles :
  erreurs propres. CSV avec BOM, octet NUL, guillemet non fermé, lignes de
  longueur variable : aucun plantage.

Archives (`archive extract` avec `write ./out` seulement) :
- `../evil.txt`, chemin absolu, nom PAX long qui remonte de 61 `../`,
  `../` dans un zip : refusés avant toute écriture.
- Lien symbolique (tar et zip avec mode `S_IFLNK`), lien dur vers
  `/etc/passwd` : refusés (« l'archive contient un lien »).
- Périphérique caractère, FIFO (tar) : ignorés. Fichier de mode `S_IFCHR`
  dans un zip : écrit comme un fichier ordinaire, sans conséquence.
- Noms Windows `..\..\x` sous Linux : écrits comme un nom de fichier
  littéral dans la destination. Sous Windows, `safe_entry` les refuserait
  (composants `ParentDir`) ; je ne l'ai pas testé sous Windows.
- Fichier puis dossier du même nom : erreur e/s, rien hors de la
  destination.

SQLite :
- `ATTACH` littéral ou par paramètre, `VACUUM INTO 'chemin'` et
  `VACUUM INTO ?` : refusés.
- `load_extension()` : refusé. `fts3_tokenizer('x', pointeur)` :
  « fts3tokenize disabled ». La forme à un argument rend une valeur vide :
  aucune fuite d'adresse observée.
- `readfile()` : n'existe pas. `sqlite_dbpage` : n'existe pas.
- Une requête qui écrit (`PRAGMA journal_mode=WAL`, `CREATE VIRTUAL
  TABLE`, triggers) avec seulement `read` : refusée par `check_write`.
- `-wal`/`-shm` piégés en liens symboliques vers un fichier de la victime :
  SQLite refuse, la victime est intacte (voir E-06).
- Chemin de base de la forme `file:…` : impossible. `to_path` rend toujours
  un chemin absolu, donc SQLite n'interprète jamais d'URI.

HTTP (serveur local `127.0.0.1`) :
- 200 000 en-têtes de 1 Ko : refusé par ureq (« more than 100 header
  fields »).
- Redirection en boucle : « trop de redirections » après 5 sauts.
  Redirection vers `file:///etc/passwd` : refusée. Redirection vers
  `[::1]` avec `web 127.0.0.1` : refusée. `localhost` avec
  `web 127.0.0.1` : refusé.
- `127.1`, `0x7f000001`, `127.0.0.1.`, `user@127.0.0.1`, `HTTP://` :
  normalisés par `url` vers le même hôte autorisé, donc pas de
  contournement.
- Corps non UTF-8 : erreur propre. `Content-Encoding: gzip` de 100 Mo :
  non décompressé (ureq est compilé sans `gzip`), erreur propre, donc pas
  de bombe de décompression.
- JSON profond dans une réponse : borné par serde_json (128 niveaux).

Sortie de programmes et affichage :
- `let x = (!yes)` sous `ulimit -v` : échec d'allocation rattrapé
  (`try_reserve`), `yes` arrêté, erreur propre. `time` est respecté dans
  ce chemin.
- `to json` échappe correctement les caractères de contrôle des noms de
  fichiers (`\u001b`, `\n`, `\r`).
