# Feuille de route de VXS

Idées pour la suite, classées par priorité (après les chantiers 1 à 5).

## Priorité 1 : confiance
1. **Audit de sécurité extérieur** : la relecture actuelle a été faite par l'auteur du code.
2. **Fuzzing continu** (cargo-fuzz) en plus du fuzzing des tests.
3. **Confinement** : AppContainer sous Windows (fichiers et réseau des programmes externes) ; sockets Unix sous Linux.

## Priorité 2 : adoption
4. **Paquets officiels** : `apt install vxs` (Debian/Ubuntu), `winget install vxs` (Windows).
5. **`vxs convert` plus complet** : `$(commande)`, `$1`/`$2`, `&&`, petites fonctions ; chemins contenus dans des variables pour le `needs` proposé.
6. **Site de documentation** : tutoriel « VXS en 15 minutes », page « bash → VXS ».
7. **Annuaire de modules** pour `vxs add`.

## Priorité 3 : usage quotidien
8. ~~**Contrôle des tâches** : Ctrl-Z, `bg`, `fg`.~~ **Fait** (Linux ; reste : lancer directement en arrière-plan avec `&`).
9. **Expressions dans le texte** : `"total : (1 + 2)"`.
10. **Machine virtuelle pour les fonctions `def`** (aujourd'hui : boucles `each` / `where` / `for`).
11. **`vxs build` multiplateforme** : exécutable Windows depuis Linux, ARM (Raspberry Pi).

## Priorité 4 : VinX OS
12. **Intégration système** : scripts de démarrage, tâches planifiées et outils d'administration en VXS ; journal d'audit et `vxs undo` comme « boîte noire ».
13. **Politique globale** : mode strict (`needs` obligatoire) et `vxs trust` pour les scripts système.

## Coloration syntaxique (propositions)
Voir la maquette interactive : thèmes, couleurs réglables et améliorations proposées
(couleurs distinctes pour les unités, dates, champs `.x`, blocs `needs`, secrets…).

**Fait** : tailles/durées, champs, pipeline `->`, verbes `needs`, fonctions `def`,
`secret`/`reveal`, `^`, accolades par niveau, variable inconnue soulignée (REPL).
**Reste** : couleurs réglables (`VXS_COLORS`), dates, soulignement ondulé des
diagnostics de `vxs check` directement dans le texte de l'IDE.

## Programmes interactifs vérifiés (Linux, REPL)
| Programme | Vérifié |
|---|---|
| sudo | mot de passe, mauvais mot de passe, Ctrl-C à l'invite, Ctrl-Z |
| ssh | session, commande unique, résultat capturé (`let h = (^ssh … whoami)`), Ctrl-C/Ctrl-Z transmis à la machine distante, `~^Z` puis `fg` |
| htop | affichage, Ctrl-Z/`fg`, quitter par `q` ou Ctrl-C |
| git | `git log` (pager), `git add -p`, `git commit` avec vim (Ctrl-Z/`fg` dans l'éditeur) |
| vim, less | Ctrl-Z/`fg`, enregistrement |
