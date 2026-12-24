# Continuer à auditer et optimiser VXS

## Auditer

1. **Changer d'auditeurs.** Les 23 failles ont été trouvées par des IA du même modèle. Relancer le même [cahier des charges](cahier-des-charges.md) avec d'autres IA (GPT, Gemini…) et, avant la 1.0, une personne qui connaît la sécurité Linux. Règle inchangée : une faille ne compte que si un test la prouve.
2. **Auditer ce qui est nouveau** à chaque version : en décembre 2026, `wasm`, les closures, `match`, `--step` et la compilation des `def`. Le CHANGELOG dit quoi regarder.
3. **Fuzzing plus long.** `tests/fuzz.rs` tourne à chaque CI, mais quelques secondes seulement. Une nuit de `cargo fuzz` sur l'analyseur, `from json/csv/yaml` et `vxs convert` trouve ce que les tests ne trouvent pas.
4. **Tests de mutation** (`cargo mutants`) : ils modifient le code exprès ; si aucun test n'échoue, une partie n'est pas vraiment testée. À faire d'abord sur `permissions.rs`, `trash.rs` et `audit.rs`.
5. **Couverture** (`cargo llvm-cov`) : montre les lignes jamais exécutées par les tests.
6. **Dépendances** : `cargo audit` (failles connues) et `cargo deny` (licences, doublons) dans la CI.
7. **Testeurs d'usage** : refaire les 4 profils (débutant, bash, admin, IDE) à chaque bêta ; leurs rapports vont dans `docs/tests-usage/`.

## Optimiser

1. **Mesurer d'abord** : `vxs --profile script.vxs` montre les lignes lentes d'un script ; `bench/comparaison/mesure.sh` compare à Python et Lua.
2. **Chercher dans le code** avec un profileur (`valgrind --tool=callgrind` avec `cargo build --profile profiling`) : c'est ainsi qu'on a vu que 16 % du temps de `fib` partait dans la recherche des fonctions par nom.
3. Pistes restantes, par gain attendu :
   - construction de textes (`"item-$i"`) : 2,5 fois plus lente que Python ;
   - appels de fonctions : encore 2 fois plus lents que Python (création des arguments à chaque appel) ;
   - compiler aussi les `def` qui appellent des commandes intégrées (`length`, `upper`…).
4. Ne garder une optimisation que si un test prouve que le résultat est identique (`tests/step16_vm.rs`, `def_compile_comme_l_interpreteur`).
