# Benchmark VXS / Python / Rust

La même tâche écrite trois fois : `*.vxs`, `bench.py`, `bench.rs`.

```bash
cargo build --release
./bench/bench.sh
```

Résultats (Linux, meilleur de 3 essais) :

| Tâche | VXS | Python 3.13 | Rust |
|---|---|---|---|
| calcul : somme de (i·i) mod 7 sur 1 million d'entiers | 0,15 s | 0,07 s | 0,005 s |
| fichiers : total des `.log` > 2 ko parmi 3000 fichiers | **0,017 s** | 0,027 s | 0,005 s |
| CSV : total par ville sur 200 000 lignes | **0,18 s** | 0,21 s | 0,017 s |
| processus : lancer 300 fois `git --version` | 0,50 s | 0,48 s | 0,41 s |

À retenir :
- **Fichiers et programmes : le cœur du métier d'un shell.** Sur les fichiers, VXS est plus rapide que Python parce que `ls` est écrit en Rust. Pour lancer des programmes, VXS est proche de Python et de Rust, car c'est surtout le système qui travaille.
- **Calcul pur : environ 2 fois plus lent que Python et 30 fois plus lent que Rust.** VXS est interprété et vérifie chaque valeur (types, dépassements). Pour un gros calcul, mieux vaut Rust ou Python.
- **CSV : maintenant plus rapide que Python**, alors que chaque cellule est convertie dans son type (nombre, date…). Historique : 0,79 s au départ, 0,33 s après l'étape 11, 0,18 s après l'optimisation (allocateur mimalloc, LTO, moins de copies).
- Optimisations de l'interpréteur : une seule portée par boucle `each`, `(expr)` et corps simples évalués sans monter de pipeline, calcul direct sur deux entiers, `sum` sans copie de la liste.
- `each --parallel` répartit le travail sur les cœurs quand chaque élément est lent, par exemple une requête web ou une conversion d'image.

Sur Windows, depuis le dossier `bench` : `python prepare.py`, puis par exemple `Measure-Command { vxs csv.vxs }` et `Measure-Command { python bench.py csv }` dans PowerShell. Le script `bench.sh` est pour Linux.
