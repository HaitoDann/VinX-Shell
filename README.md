# VXS — VinX Shell

Un shell sécurisé écrit en Rust, futur shell officiel de VinX OS. Il tourne d'abord sous Linux.

## Principes

- **Valeurs typées** (`string`, `int`, `float`, `size`, `path`, `list`, `record`). Rien n'est jamais redécoupé : une variable vaut toujours **un seul** argument, et l'injection est impossible par construction.
- **Toute erreur arrête le script**, y compris un programme externe qui renvoie un code non nul.
- **Permissions déclarées** en tête de script avec `needs:`. Un script sans `needs:` n'a **aucun droit**.
- **`--dry-run`** : les programmes externes sont affichés au lieu d'être lancés.
- **Pas de `sh -c`** : les programmes externes reçoivent un argv direct.

## Utilisation

```bash
cargo build --release
./target/release/vxs                        # REPL avec coloration syntaxique
./target/release/vxs examples/02_pipeline.vxs
./target/release/vxs --dry-run examples/05_dry_run.vxs
./target/release/vxs -c 'print (1 + 2)'
```

## La syntaxe en 6 règles

1. **Une commande, c'est un nom suivi d'arguments** : `ls ~/docs`. Un mot qui commence par une lettre en tête de ligne est une commande. `^nom` force un programme externe (`^./build.sh`).
2. **`let` crée une variable, `$` la lit** : `let nom = "Ana"`, puis `print $nom`. `let mut` la rend modifiable (`n = $n + 1`). Pour un champ : `$f.size`.
3. **Interpolation** : `"Bonjour {nom}"`. Le résultat reste une seule chaîne. Les guillemets simples `'…'` n'interpolent pas.
4. **`|` transmet une valeur** : `ls . | where size > 1mb | sort size --desc | select name size`.
5. **`if` et `for` utilisent des accolades** : `if $x > 3 { … } else { … }` et `for f in (ls .) { … }`.
6. **`needs:` sur la première ligne** : `needs: fs.read ~/docs, fs.write ~/backup, proc.exec [git, gzip], net.none`.

Les opérateurs doivent être entourés d'espaces (`$x > 3`), ce qui lève toute ambiguïté avec les options comme `-la`.

### Littéraux

| Écriture | Type |
|---|---|
| `42`, `-3` | int |
| `1.5` | float |
| `10kb`, `2mb`, `1kib` | size (kb = 1000 octets, kib = 1024) |
| `~/docs`, `./a`, `/etc`, `..` | path (développé en chemin absolu) |
| `"texte"`, `'brut'`, mot nu dans les arguments | string |
| `true`, `false`, `null` | bool, nothing |
| `[1, 2]`, `{nom: "a", n: 1}` | list, record |

### Builtins (étape 1)

`print`, `ls [--all]`, `cd`, `pwd`, `sort [champ] [--desc]`, `select champ…`, `first [n]`, `length`, `lines`, `trim`, `describe`, et `where <condition>`, dans laquelle les noms nus désignent les champs de la ligne.

### Programmes externes

- Leur sortie est capturée comme `string` quand elle est utilisée (`let`, `( … )`, `|`), sinon elle s'affiche directement.
- `| lines` transforme ce texte en liste.
- Conversion des valeurs passées en argument : un `path` devient un chemin absolu, un `size` un nombre d'octets. Une liste ou un record provoque une erreur.

## Architecture

```
src/
  lexer.rs        texte → jetons (mode tolérant pour la coloration)
  parser.rs       jetons → AST (descente récursive + Pratt)
  ast.rs          structures de l'arbre
  value.rs        valeurs typées, comparaison, affichage en tableau
  interpreter.rs  exécution tree-walking, appels externes, dry-run
  builtins.rs     commandes intégrées
  permissions.rs  needs:, canonisation des chemins, vérifications
  highlight.rs    coloration syntaxique dynamique du REPL
  main.rs         CLI et REPL (rustyline)
```

## Limites connues (prévues pour les étapes suivantes)

- Un programme externe autorisé par `proc.exec` n'est pas confiné (réseau, fichiers). Prévu : Landlock et seccomp, puis l'OS.
- La journalisation, `try/catch`, `?` et `??` ne sont pas encore implémentés.
- Entre deux programmes externes, les données passent par un tampon en mémoire et non par un flux.
- Les dates sont pour l'instant des entiers (secondes Unix, champ `modified`).

## Licence

MIT OR Apache-2.0
