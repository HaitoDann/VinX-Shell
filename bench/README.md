# Benchmark VXS / Python / Rust

La même tâche écrite trois fois : `*.vxs`, `bench.py`, `bench.rs`.

```bash
cargo build --release
./bench/bench.sh
```

Résultats (Linux, meilleur de 3 essais) :

| Tâche | VXS | Python 3.13 | Rust |
|---|---|---|---|
| calcul : somme de (i·i) mod 7 sur 1 million d'entiers | **0,05 s** | 0,07 s | 0,005 s |
| fichiers : total des `.log` > 2 ko parmi 3000 fichiers | **0,017 s** | 0,027 s | 0,005 s |
| CSV : total par ville sur 200 000 lignes | **0,18 s** | 0,21 s | 0,017 s |
| processus : lancer 300 fois `git --version` | 0,50 s | 0,48 s | 0,41 s |

À retenir :
- **Fichiers et programmes : le cœur du métier d'un shell.** Sur les fichiers, VXS est plus rapide que Python parce que `ls` est écrit en Rust. Pour lancer des programmes, VXS est proche de Python et de Rust, car c'est surtout le système qui travaille.
- **Calcul pur : maintenant plus rapide que Python** grâce à la machine virtuelle (chantier 4), environ 10 fois plus lent que Rust. Chaque valeur reste vérifiée (types, dépassements).
- Chantier 4, même machine, meilleur de 3 essais, avant → après : calcul 0,156 s → 0,052 s (×3,0 ; instructions exécutées 1 170 M → 292 M, mesurées avec callgrind) ; fichiers 0,020 → 0,021 s ; CSV 0,157 → 0,144 s ; processus 0,69 → 0,72 s (écarts dans le bruit de mesure). `VXS_VM=0` permet de refaire la comparaison.
- **CSV : maintenant plus rapide que Python**, alors que chaque cellule est convertie dans son type (nombre, date…). Historique : 0,79 s au départ, 0,33 s après l'étape 11, 0,18 s après l'optimisation (allocateur mimalloc, LTO, moins de copies).
- Optimisations de l'interpréteur : une seule portée par boucle `each`, `(expr)` et corps simples évalués sans monter de pipeline, calcul direct sur deux entiers, `sum` sans copie de la liste.
- `each --parallel` répartit le travail sur les cœurs quand chaque élément est lent, par exemple une requête web ou une conversion d'image.

Sur Windows, depuis le dossier `bench` : `python prepare.py`, puis par exemple `Measure-Command { vxs csv.vxs }` et `Measure-Command { python bench.py csv }` dans PowerShell. Le script `bench.sh` est pour Linux.
