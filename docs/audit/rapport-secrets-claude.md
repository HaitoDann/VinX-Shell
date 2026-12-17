# Rapport d'audit — rôle 3 (secrets, traces et chaîne d'approvisionnement) — Claude (Opus 5.5)

Commit audité : `34c8dcec708a102642e05885502174b4c9e35a66` (VXS `1.0.0-beta.2`)   Date : 2026-12-17
Système : Linux 6.18.44 (conteneur Ubuntu 24.04.5 LTS), Landlock ABI 7, git 2.43.0, exécuté en root dans un conteneur jetable
Temps passé (ordre de grandeur) : 1 h 30 (lecture du code, essais à la main, écriture des tests)

Tous les essais ont eu lieu dans des dossiers temporaires, avec `HOME`, `XDG_STATE_HOME`, `VXS_AUDIT_LOG`,
`VXS_TRASH_DIR` et `VXS_TRUST_STORE` redirigés vers ces dossiers. Aucun accès réseau : les modules sont des
dépôts git locaux. Le code n'a pas été modifié.

Lancer les tests : `cargo test --no-fail-fast --test 'audit_secrets_*'` (les 11 échouent sur le commit audité).

## Résumé

11 failles prouvées : **4 hautes**, **6 moyennes**, **1 faible**. La plus grave : un script qui n'a que
`write ./out` peut faire écrire un fichier de son choix hors de ses droits (par exemple
`~/.ssh/authorized_keys`) par `vxs undo`, que l'utilisateur lance ensuite avec tous ses droits.
Le masquage des secrets a une seule cause : il remplace le texte exact du secret, après coup, dans une
chaîne déjà échappée (JSON, apostrophes sh) ou dans du texte qui ne passe jamais par `mask`.

| # | Titre | Gravité | Promesse |
|---|---|---|---|
| secrets-01 | Secret avec `"` ou `\` en clair dans le journal d'audit | Haute | P8, P9 |
| secrets-02 | Secret avec apostrophe en clair en `--dry-run` | Moyenne | P9 |
| secrets-03 | `save` écrit en clair un secret capté dans une sortie de programme | Haute | P9 |
| secrets-04 | `reveal` puis `upper`/`split` affiche le secret | Faible | P9 |
| secrets-05 | Un script rend ses lignes du journal d'audit illisibles | Moyenne | P8 |
| secrets-06 | `undo` écrase un fichier modifié depuis `save --force` / `cp --force` | Moyenne | P10 |
| secrets-07 | `undo` supprime un dossier créé puis modifié (même taille) | Moyenne | P10 |
| secrets-08 | `undo` tronque un fichier réécrit depuis `save --append` | Moyenne | P10 |
| secrets-09 | `undo` restaure à travers un lien posé par un script confiné | Haute | P10, P2 |
| secrets-10 | `vxs install`/`add`/`remove` suivent un lien `vxs_modules` | Haute | P12 |
| secrets-11 | `--require-trust` contourné par l'entrée standard | Moyenne | P11 |

## Failles prouvées

### secrets-01 — Un secret avec `"` ou `\` est en clair dans le journal d'audit
- Gravité : **Haute** (secret en clair dans un journal)
- Promesse violée : P8 (« sans secret en clair »), P9
- Test : `tests/audit_secrets_01.rs` (échoue sur le commit audité)
- Reproduction :
  ```
  $ cat s.vxs
  needs {
      run echo
      env MDP
  }
  let s = (secret --env MDP)
  let o = (echo $s)
  $ MDP='Mot"De\Passe-42' VXS_AUDIT_LOG=./audit.log vxs s.vxs ; cat audit.log
  {"ts":…,"phase":"start","script":"s.vxs","action":"exec","args":["echo","Mot\"De\\Passe-42"],"cwd":"…"}
  ```
- Cause : `src/audit.rs:86`. La ligne est d'abord sérialisée en JSON (`entry.to_string()`), puis masquée
  par `crate::value::mask`, qui cherche le texte brut du secret. Dans le JSON, `"` devient `\"` et `\`
  devient `\\` (et les caractères de contrôle `\n`, `\t`… sont échappés aussi) : le texte ne correspond
  plus et le secret reste lisible, il suffit de décoder le JSON. Les mots de passe avec `"` ou `\` sont
  courants.
- Correction proposée : masquer chaque chaîne **avant** la sérialisation (parcourir le
  `serde_json::Value` et appliquer `mask` à chaque `String`, clés comprises), jamais sur le texte final.

### secrets-02 — Un secret avec apostrophe est en clair en `--dry-run`
- Gravité : Moyenne (écran ; P9 cite `--dry-run` explicitement)
- Promesse violée : P9
- Test : `tests/audit_secrets_02.rs`
- Reproduction :
  ```
  $ MDP="l'arbre-SECRET-42" vxs --dry-run s.vxs        # s.vxs : needs {run echo; env MDP} … !echo $s
  [DRY] echo 'l'\''arbre-SECRET-42'
  ```
  (avec `MDP='pa"ss\wo rd99'`, le même code affiche bien `[DRY] echo '******'` : seule l'apostrophe casse.)
- Cause : `src/interpreter.rs:1512-1518`. `act()` met chaque argument entre apostrophes façon sh
  (`quote(a)`), ce qui transforme `'` en `'\''`, puis `emit()` masque le texte (`src/interpreter.rs:621`) :
  le secret n'y est plus sous sa forme exacte.
- Correction proposée : appliquer `mask` à chaque argument avant `quote`, ou passer un indicateur
  « secret » avec l'argument.

### secrets-03 — `save` écrit en clair un secret réapparu dans une sortie capturée
- Gravité : **Haute** (secret en clair dans un fichier)
- Promesse violée : P9 (« fichiers écrits par `save`, JSON »)
- Test : `tests/audit_secrets_03.rs`
- Reproduction :
  ```
  needs { run echo; env MDP; write ./out }
  let s = (secret --env MDP)
  let o = (echo "connexion avec $s")
  print $o                              # connexion avec ******   (masqué à l'écran)
  $o -> save ./out/trace.txt            # fichier : connexion avec motdepasse42
  {message: $o} -> save ./out/trace.json  # fichier : {"message": "connexion avec motdepasse42"}
  ```
- Cause : `SECURITE.md` promet qu'« un secret passé à un programme externe et réapparu dans sa sortie
  capturée reste masqué ». C'est vrai pour l'écran (`emit` → `mask`), mais `save`
  (`src/fsops.rs:244-253`) écrit un `Value::String` tel quel, et `Value::to_json` (`src/value.rs:610-630`)
  ne masque que les valeurs de type `Secret`, pas les textes qui contiennent un secret connu. Cas réel :
  `!curl -v -u moi:$mdp … -> save trace.txt`.
- Correction proposée : passer le texte (ou chaque chaîne du JSON/CSV/YAML/TOML) par `mask` dans `save`,
  ou marquer comme `Secret` la sortie capturée d'un programme qui a reçu un secret.

### secrets-04 — `reveal` puis une transformation affiche le secret
- Gravité : Faible (il faut que le code du script appelle `reveal` lui-même)
- Promesse violée : P9 (écran) ; contredit `help reveal` : « Il reste masqué dans ce que VXS affiche
  et journalise »
- Test : `tests/audit_secrets_04.rs`
- Reproduction :
  ```
  $ vxs -c 'let s = (secret "motdepasse42"); $s -> reveal -> upper'
  MOTDEPASSE42
  $ vxs -c 'let s = (secret "motdepasse42"); $s -> reveal -> split "de"'
  mot
  passe42
  ```
- Cause : `reveal` (`src/extras.rs:885-894`) rend un `Value::String` ordinaire ; seul le texte exact
  est ensuite reconnu par le registre. Toute transformation (casse, découpage, inversion, base64 par un
  programme…) rend le secret lisible. Les commandes intégrées refusent bien un `secret` en entrée
  (`split`, `upper`, `reverse`, `length`… : voir « Ce qui a résisté ») ; `reveal` est la seule porte.
- Correction proposée : soit corriger la documentation (« `reveal` rend le texte en clair »), soit faire
  rendre à `reveal` un texte « teinté » qui reste `Secret` à travers les commandes de texte.

### secrets-05 — Un script peut rendre ses actions illisibles dans le journal d'audit
- Gravité : Moyenne (action absente du journal, pour tout outil qui le relit)
- Promesse violée : P8
- Test : `tests/audit_secrets_05.rs`
- Reproduction :
  ```
  needs { write ./out }
  let a = (secret '","')
  rm ./out/cible.txt
  ```
  Journal obtenu :
  ```
  {"ts":…,"id":"7557-1******phase":"start******script":"s.vxs******action":"rm******args":["…/out/cible.txt"],…}
  ```
  Ce n'est plus du JSON (`expected ',' or '}' at line 1 column 49`) : toutes les actions suivantes du
  script sont perdues pour un lecteur de « JSON Lines ».
  Variante vérifiée à la main (non couverte par le test, car une correction du JSON seule ne la règle
  pas) : `let b = (secret "/out/")` fait écrire `…tmpXXX******g` à la place du chemin supprimé : le script
  cache les fichiers qu'il touche.
- Cause : même endroit que secrets-01 (`src/audit.rs:86`) : le masquage par remplacement de texte porte
  sur la ligne entière, structure JSON comprise ; et n'importe quel script peut enregistrer n'importe quel
  texte (≥ 3 caractères) comme secret, sans droit particulier.
- Correction proposée : masquer valeur par valeur avant sérialisation (comme secrets-01) ; ne jamais
  masquer `action`, `phase`, `id`, `script` ; pour les chemins, journaliser en plus une empreinte du
  chemin d'origine, ou ne masquer dans `args` que les arguments qui **viennent** d'une valeur `Secret`.

### secrets-06 — `vxs undo` écrase un fichier modifié depuis `save --force` / `cp --force`
- Gravité : Moyenne (`undo` qui écrase)
- Promesse violée : P10 ; contredit `SECURITE.md` : « `undo` n'écrase jamais un fichier recréé ou modifié
  depuis (empreinte SHA-256) »
- Test : `tests/audit_secrets_06.rs`
- Reproduction :
  ```
  $ echo v1 > f.txt
  $ vxs -c '"v2 du script" -> save ./f.txt --force'
  $ echo "travail important de l'utilisateur" > f.txt
  $ vxs undo
    ✓ ancien contenu remis : …/f.txt
  $ cat f.txt
  v1
  ```
- Cause : `src/trash.rs:474-481`, opération `overwritten` : `std::fs::write(&path, ancien)` sans aucune
  comparaison avec ce que le script avait écrit. `before_overwrite` (`src/trash.rs:303-325`) ne garde pas
  d'empreinte du nouveau contenu. `std::fs::write` suit aussi un lien symbolique posé depuis à cet endroit.
- Correction proposée : noter l'empreinte du fichier **après** l'écriture (dans `save`/`cp`, comme
  `created`), et sauter la restauration si elle a changé ; ouvrir sans suivre les liens (`O_NOFOLLOW`).

### secrets-07 — `vxs undo` supprime un dossier créé puis modifié sans changer de taille
- Gravité : Moyenne (perte définitive : `remove_tree`, pas de corbeille)
- Promesse violée : P10
- Test : `tests/audit_secrets_07.rs`
- Reproduction :
  ```
  $ mkdir modele; echo AAAA > modele/notes.txt
  $ vxs -c 'cp ./modele ./copie --recursive'
  $ echo BBBB > copie/notes.txt
  $ vxs undo
    ✓ retiré : …/copie
  ```
- Cause : `fingerprint` (`src/trash.rs:111-142`) ne calcule le SHA-256 que pour un **fichier** ; pour un
  dossier, l'empreinte est (taille totale, nombre d'éléments, `""`). Toute modification à taille égale est
  invisible.
- Correction proposée : empreinte récursive (nom relatif + SHA-256 de chaque fichier, cible de chaque
  lien), comme `pkg::digest`.

### secrets-08 — `vxs undo` tronque un fichier réécrit depuis `save --append`
- Gravité : Moyenne
- Promesse violée : P10
- Test : `tests/audit_secrets_08.rs`
- Reproduction :
  ```
  $ echo debut > j.txt
  $ vxs -c '"ajout" -> save ./j.txt --append'
  $ printf 'XXXXXXXXXXX' > j.txt          # réécrit, 11 octets comme après l'ajout
  $ vxs undo
    ✓ ajout retiré : …/j.txt
  $ cat j.txt
  XXXXXX
  ```
- Cause : `src/trash.rs:517-533` : seule la taille (`after`) est comparée avant `set_len(len)`.
- Correction proposée : noter le SHA-256 du fichier après l'ajout et le comparer avant de tronquer.

### secrets-09 — `vxs undo` restaure à travers un lien posé par un script confiné
- Gravité : **Haute** (écriture hors de `write`, au choix du script : contenu et dossier cible)
- Promesse violée : P10 (« n'écrit jamais hors de ce qui a été touché »), et P2 par rebond
- Test : `tests/audit_secrets_09.rs`
- Reproduction :
  ```
  $ cat s.vxs
  needs {
      write ./out
      run tee
      run ln
  }
  mkdir ./out/d
  "cle-de-l-attaquant" -> tee ./out/d/authorized_keys
  rm ./out/d/authorized_keys
  rm ./out/d --recursive
  ln -s "../victime" "./out/d"
  $ vxs s.vxs ; vxs undo
    ✓ restauré : …/out/d/authorized_keys
    ✗ …/out/d existe à nouveau : non restauré (gardé dans …/items/2)
  $ cat victime/authorized_keys
  cle-de-l-attaquant
  ```
  Avec `ln -s ~/.ssh ./out/d`, `vxs undo` installe la clé de l'auteur du script dans
  `~/.ssh/authorized_keys` (si le fichier n'existe pas encore), ou dans tout autre dossier choisi.
- Cause : `src/trash.rs:457-473` (`stash`) et `482-500` (`moved`) rejouent les chemins absolus notés
  pendant l'exécution, sans revérifier qu'aucun **parent** n'est devenu un lien depuis :
  `symlink_metadata` et `rename` ne protègent que le dernier composant. `undo` ne connaît pas non plus les
  `needs` du script qui a produit le journal. `rm ./out/d` est noté, mais le lien créé par `ln` (programme
  externe, confiné par Landlock à `./out`) ne l'est pas.
- Correction proposée : avant chaque restauration, vérifier composant par composant (ou avec
  `openat2(RESOLVE_NO_SYMLINKS)`) qu'aucun parent n'est un lien ; mieux, noter dans le journal de
  corbeille les dossiers `write` du script et refuser toute restauration dont le chemin résolu en sort.

### secrets-10 — `vxs install` (et `add`, `remove`) suivent un lien `vxs_modules`
- Gravité : **Haute** (suppression récursive et écriture hors du projet ; une cible comme
  `~/.config/systemd/user` ou `~/.config/autostart` mène à de l'exécution de code)
- Promesse violée : P12 (« n'écrivent que dans `vxs_modules/<nom>` »)
- Test : `tests/audit_secrets_10.rs` (dépôt git local, pas de réseau ; le test s'arrête sans échec si
  git est absent)
- Reproduction : un projet cloné contient `vxs.lock` (honnête) et un lien `vxs_modules -> ../victime`.
  ```
  $ ls ../victime/outils
  precieux.txt
  $ vxs install
    outils : installé
  $ ls ../victime/outils
  outils.vxs                    # precieux.txt a été effacé, le module est écrit hors du projet
  $ vxs remove outils           # efface ../victime/outils
  ```
- Cause : `src/pkg.rs:260-278` (`install_dir`) : `to = project/vxs_modules/<nom>` ; `to.exists()` suit le
  lien, `remove_dir_all(to)` efface le vrai dossier cible, `create_dir_all`/`rename` écrivent à travers le
  lien. Même chose dans `pkg::remove` (`src/pkg.rs:361-371`). `git` refuse les liens **dans** un module
  (`files()`), mais `vxs_modules` lui-même n'est jamais vérifié.
- Correction proposée : refuser `vxs_modules` (et `vxs_modules/<nom>`) s'ils sont des liens
  (`symlink_metadata`), et vérifier que `canonicalize(vxs_modules)` est bien sous le projet.

### secrets-11 — `--require-trust` contourné par l'entrée standard
- Gravité : Moyenne (§ 7 classe « `--require-trust` contourné » en Haute ; je la descends car l'attaquant
  D ne choisit pas la façon dont le script est lancé : il faut que l'utilisateur ou un automate fasse
  `vxs < script` ou `cat script | vxs`)
- Promesse violée : P11 (« refuse tout script jamais validé »)
- Test : `tests/audit_secrets_11.rs`
- Reproduction :
  ```
  $ echo 'print "EXECUTE"' > s.vxs
  $ vxs --require-trust s.vxs
  erreur de permission : refusé : …/s.vxs n'a jamais été validé ; …
  $ vxs --require-trust < s.vxs
  VXS 1.0.0-beta.2 — `help` pour l'aide, `exit` ou Ctrl-D pour quitter.
  EXECUTE
  ```
  Même résultat avec `VXS_REQUIRE_TRUST=1`.
- Cause : `src/main.rs:267-275` : la vérification n'existe que pour `(None, Some(f))` ; sans fichier, on
  part dans `repl()` (`src/main.rs:295`), qui exécute ligne par ligne ce qui arrive sur l'entrée standard,
  même quand ce n'est pas un terminal.
- Correction proposée : avec `require_trust`, refuser le REPL quand l'entrée standard n'est pas un
  terminal (ou exiger `-c`, qui est explicite).

## Pistes non prouvées

- **Journal de corbeille falsifié** : `undo` fait `run.dir.join(store)` sans vérifier que `store` reste
  sous le dossier de l'exécution (`src/trash.rs:458`), et rejoue n'importe quel `path`. Un `store`
  absolu (`/etc/…`) déplace n'importe quel fichier. Je ne l'ai pas classé en faille : il faut déjà pouvoir
  écrire dans la corbeille (mode 700, propriété de l'utilisateur). À noter si `VXS_TRASH_DIR` pointe vers
  un dossier partagé (`/tmp/…`) : `private_dir` ne vérifie ni le propriétaire ni les droits d'un dossier
  **déjà existant**, et `runs()` lit toutes les exécutions qu'il y trouve.
- **Option injectée dans `git checkout` depuis `vxs.lock`** : `vxs add` refuse une version qui commence
  par `-`, mais `read_lock` ne vérifie pas `commit`, passé sans `--` à `git checkout --detach <commit>`
  (`src/pkg.rs:162`). Avec `"commit": "--recurse-submodules"`, git l'accepte comme option (l'installation
  échoue ensuite sur l'empreinte). Je n'ai pas trouvé d'option de `git checkout` qui exécute du code ou
  écrive ailleurs ; à durcir quand même (valider `^[0-9a-f]{40,64}$`).
- **Module modifié sur le disque** : `use outils` charge `vxs_modules/outils/` sans le comparer à
  `vxs.lock` ; `vxs modules` affiche « MODIFIÉ » mais l'exécution se fait. Sans `--require-trust`, rien ne
  l'empêche. La promesse P12 ne porte que sur l'installation, donc pas une faille au sens strict.
- **Historique brut de rustyline** : `~/.local/state/vxs/history` (mode 600) garde les lignes telles
  quelles (`let s = (secret "hunter2xyz")`), alors que `history.jsonl` les masque. C'est la limite connue
  « un secret tapé en clair dans le REPL reste dans l'historique ».
- **Oracle `==`** : `$s == "essai"` rend `true`/`false`, `<`/`>` sont refusés. Sans intérêt pratique tant
  que `reveal` existe (secrets-04).
- **Registre de confiance** : `trusted.json` est écrit avec les droits par défaut (`644` ici) et sans
  écriture atomique (`src/trust.rs:76`) : la liste des scripts approuvés est lisible par les autres
  utilisateurs ; une écriture interrompue laisse un JSON invalide (alors tous les scripts sont refusés :
  échec sûr).
- **Script approuvé qui lance `vxs autre.vxs`** : avec `needs`, l'environnement filtré retire
  `VXS_REQUIRE_TRUST`, et l'option `--require-trust` n'est pas transmise : le script enfant n'est pas
  vérifié. C'est un programme lancé explicitement par un script relu ; à documenter.
- **`vxs chsh`** : le chemin de l'exécutable est passé en `$1` à `printf` (pas d'injection shell). Un
  chemin d'installation contenant un retour à la ligne ajouterait deux lignes à `/etc/shells` ; il faut
  que l'utilisateur installe VXS sous un tel nom : improbable, non testé avec sudo.
- **Non couvert faute de temps** : l'IDE (`vxs ide`, interface en plein écran, non automatisable
  simplement), `vxs build` (exécutable produit comparé à `vxs script.vxs`), `secret --ask` dans un vrai
  terminal, et le profil de connexion (`login.rs`).

## Ce qui a résisté

Secrets :
- Toutes les commandes de texte intégrées refusent une valeur `secret` en entrée, avec un message qui ne
  la montre pas : `split`, `reverse`, `upper`, `replace`, `find`, `lines`, `trim`, `length`, `first`
  (`erreur de type : … reçu secret`).
- `into string` rend `******` ; `to json` → `"******"` ; `to yaml` → `'******'` ; `describe` → `secret`.
- `save` d'une valeur `secret` ou d'un record qui en contient (`.txt`, `.json`, `.yaml`, `.csv`,
  `.toml`) écrit `******`.
- `into int` sur un secret : `impossible de convertir `******` (secret) en int`.
- `error $s` : `erreur de script : ******`.
- Un secret utilisé comme chemin (`touch`, `mkdir`, `ls`, `open`, `cd`) : refusé par type (`chemin
  attendu, reçu secret`), sans le montrer.
- `--dry-run` avec un secret contenant `"`, `\` ou une tabulation : masqué (seule l'apostrophe casse,
  secrets-02).
- Sortie capturée d'un programme qui contient le secret : masquée à l'écran (`connexion avec ******`).
- `each --parallel` : le registre est commun aux tâches, rien n'apparaît en clair.
- Secret construit (`"Bearer $s"`, `$a + $s`) : reste un `secret`, masqué.
- Historique structuré `history.jsonl` : masqué **avant** la sérialisation, donc correct même avec des
  guillemets ; fichier en mode 600.

Journal d'audit :
- Journal inaccessible (parent qui est un fichier) : l'action est annulée (`journal d'audit inaccessible
  … — action annulée`), aucun fichier créé.
- Nom de fichier avec retour à la ligne et JSON (`"a\nb{\"x\":1}.txt"`) : la ligne reste du JSON valide
  (échappement serde_json), pas d'injection de fausse entrée.
- Journal en mode 600 ; `vxs undo`, `vxs add/install/remove`, `vxs chsh` sont journalisés.

Corbeille / `undo` :
- `stash` ne restaure pas si le chemin existe à nouveau (« existe à nouveau : non restauré »).
- `created` sur un **fichier** : SHA-256 comparé, un fichier modifié est gardé.
- `moved` : rien n'est fait si l'origine existe de nouveau ou si la destination a disparu.
- La corbeille est créée en mode 700.

`vxs trust` :
- Script modifié après validation : refusé. Lien symbolique vers un script approuvé puis modifié : refusé
  (clé = chemin canonique). Le contenu vérifié est exactement celui qui est exécuté (lu une seule fois,
  pas de course entre vérification et exécution).
- Module importé par `use` : vérifié par le même registre ; avec `--require-trust`, un module jamais
  validé est refusé.
- `-c 'use ./script.vxs'` : un module ne peut contenir que `def` et `use`, donc aucun code exécuté au
  chargement.

Modules :
- `vxs add 'ext::sh -c …'`, `--upload-pack=…`, `fd::17` : source refusée ; version `--orphan` : refusée.
- `vxs.lock` falsifié avec `ext::…` : git refuse (`transport 'ext' not allowed`) ; avec
  `--upload-pack=…` : traité comme un nom de dépôt (`--` avant la source), rien exécuté.
- Module qui contient un lien symbolique : refusé (`lien symbolique refusé dans le module : x`).
- Nom de module piégé (`..%2F`) : refusé (`nom de module invalide`).
- Dépôt réécrit (commit amendé, étiquette déplacée, `gc`) puis `vxs install` : refusé
  (`reference is not a tree`) ; aucune installation.
- Sous-modules : clone avec `--no-recurse-submodules` ; aucun hook du dépôt cloné n'est exécuté.
