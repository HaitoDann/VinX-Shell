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
10. ~~**Machine virtuelle pour les fonctions `def`**~~ : fait (fonctions sans commande intégrée ni programme externe ; les autres restent interprétées).
11. **`vxs build` multiplateforme** : exécutable Windows depuis Linux, ARM (Raspberry Pi).

## Après la 1.0 : performance et code rapide
14. **Machine virtuelle pour `def`** et construction de textes plus rapide : ce sont les deux cas où VXS est en retard sur Python (voir `bench/comparaison`).
15. ~~**Modules WebAssembly**~~ : fait (`wasm fichier.wasm fonction …`). Finalement inclus de base (+1,2 Mo, démarrage inchangé) : l'interpréteur `wasmi` ne compile rien à la volée et le module ne reçoit aucun accès au système. Plus tard : passer des textes et des listes, pas seulement des nombres.
16. **VXS langage de script d'un moteur** (comme Lua dans les jeux) : VXS est déjà une bibliothèque Rust, à exposer proprement.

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

## Fait vers la 1.0

- Préparation de la 1.0 : test de compatibilité figé (`tests/compat/`), CHANGELOG et règle des numéros de version, modèles d'issue, signalement privé des failles.

- Installateur Windows double-clic (`VXS-Setup.exe`) et IDE à la PowerShell ISE : script en haut, console en bas (bêta 2).

- Messages, aide et `vxs --help` en anglais selon la langue du système (VXS_LANG pour l'imposer).
- Documentation : tutoriel et guide « je viens de bash », en français et en anglais (docs/), exemples vérifiés par les tests.
- Shell de connexion : profil sh repris, relais vers sh pour git/scp/sftp/rsync par ssh, `vxs --no-config`, `vxs chsh` (vérifié en vrai avec sshd).

## Décisions pour la 1.0
- **Compatibilité stricte** : un script qui marche en 1.0 marche dans toute 1.x ; un changement cassant n'arrive qu'en 2.0, annoncé, avec un outil de conversion. La syntaxe est figée après relecture des cas ambigus, question par question.
- **Shell de connexion** : VXS importe les réglages écrits pour sh (`/etc/profile`, `~/.profile` : PATH, langue…).
- **Distribution** : GitHub Releases d'abord (binaires Linux/Windows, `.deb`) ; apt, winget et le reste plus tard.
- **Bêta** : utilisateurs de VinX OS d'abord.
- **Langues** : français et anglais, selon la langue du système.
- **Windows** : fourni mais marqué « expérimental » en 1.0, limites écrites ; Linux est la cible.
- **Audit externe** : plus tard ; la 1.0 le dit clairement et s'appuie sur les tests et le fuzzing.

## Syntaxe 1.0 : décisions (appliquées)
1. Pipeline : `->` (forme officielle) et `|` gardés tous les deux.
2. Langage et noms de champs en anglais ; seuls messages et aide sont traduits.
3. Tailles : `kb/mb/gb` = puissances de 1 000, `kib/mib/gib` = 1 024.
4. Calcul dans un texte : `"Total : $($n * 2)"` ; le résultat reste une seule chaîne.
5. Division : `7 / 2` = 3.5 ; division entière avec `//`.
6. Programmes externes : nouveau préfixe `!` (`!git status`), sans touche morte sur clavier français ; `^` reste accepté. `vxs check` signale un programme appelé sans préfixe dans un script ; une 1.x n'ajoute pas de commande qui cache un programme courant.
7. Champ facultatif : `$conf.port?` vaut `null` s'il manque ; `?? 8080` donne une valeur par défaut. Sans `?`, l'erreur reste.
8. `if` donne une valeur : `let x = if $a { 1 } else { 2 }`.
9. Position dans une liste : `$l.0`, `$l.-1` (dernier), `$l.5?` (null si absent).
10. Listes : virgules obligatoires `[1, 2, 3]`.
11. Décimaux : toujours affichés avec un point (`1.0`), arrondis à 15 chiffres significatifs (`0.3`).
12. Comparer deux types différents est une erreur (`"5" == 5`), sauf avec `null`.
