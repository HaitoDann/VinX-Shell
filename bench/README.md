# Benchmark VXS / Python / Rust

La même tâche écrite trois fois : `*.vxs`, `bench.py`, `bench.rs`.

```bash
cargo build --release
./bench/bench.sh
```

Résultats (Linux, meilleur de 3 essais) :

| Tâche | VXS | Python 3.13 | Rust |
|---|---|---|---|
| calcul : somme de (i·i) mod 7 sur 1 million d'entiers | 0,22 s | 0,08 s | 0,004 s |
| fichiers : total des `.log` > 2 ko parmi 3000 fichiers | **0,015 s** | 0,028 s | 0,004 s |
| CSV : total par ville sur 200 000 lignes | 0,33 s | 0,21 s | 0,017 s |
| processus : lancer 300 fois `git --version` | 0,51 s | 0,43 s | 0,42 s |

À retenir :
- **Fichiers et programmes : le cœur du métier d'un shell.** Sur les fichiers, VXS est plus rapide que Python parce que `ls` est écrit en Rust. Pour lancer des programmes, VXS est proche de Python et de Rust, car c'est surtout le système qui travaille.
- **Calcul pur : environ 3 fois plus lent que Python et 60 fois plus lent que Rust.** VXS est interprété et vérifie chaque valeur (types, dépassements). Pour un gros calcul, mieux vaut Rust ou Python.
- **CSV :** environ 1,5 fois plus lent que Python, parce que chaque cellule est convertie dans son type (nombre, date…). Avant l'étape 11, VXS copiait chaque groupe de lignes en entier et prenait 0,79 s.
- `each --parallel` répartit le travail sur les cœurs quand chaque élément est lent, par exemple une requête web ou une conversion d'image.

Sur Windows, depuis le dossier `bench` : `python prepare.py`, puis par exemple `Measure-Command { vxs csv.vxs }` et `Measure-Command { python bench.py csv }` dans PowerShell. Le script `bench.sh` est pour Linux.
