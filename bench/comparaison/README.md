# VXS face à Python et Lua

Cinq petits programmes identiques (même résultat dans les trois langages).
Temps en secondes, meilleur de 3, binaire VXS `--release`, mesuré le
2026-12-17 sur la machine de développement (Linux x86-64), Python 3.13, Lua 5.4.

| Programme | Ce qu'il fait | VXS | Python | Lua |
|---|---|---|---|---|
| `boucle` | `for` + variable modifiée, 3 millions de tours | 0.190 | 0.216 | 0.027 |
| `pipeline` | même calcul écrit en pipeline (`range -> each -> sum`) | 0.091 | 0.150 | 0.027 |
| `fib` | fonction récursive `fib 24` (75 000 appels) | 0.035 | 0.016 | 0.004 |
| `texte` | 300 000 textes `"item-$i"`, filtre `contains` | 0.099 | 0.036 | 0.052 |
| `tri` | 300 000 records, filtre puis tri sur un champ | 0.117 | 0.181 | 0.204 |
| démarrage | `print 1` | 0.004 | 0.011 | 0.001 |

En bref : VXS est au niveau de Python, plus rapide sur les pipelines et les
données structurées, plus lent sur les appels de fonctions et sur la construction de textes.
Depuis le 24/12/2026, les fonctions `def` sont compilées par la machine
virtuelle et la recherche des fonctions est plus rapide : `fib` est passé de
0.056 à 0.035 s.
Lua reste 4 à 15 fois plus rapide sur le calcul pur.

Relancer : `bash bench/comparaison/mesure.sh` (Python 3 et Lua 5.4 requis).
