# Sécurité de VXS : relecture et tests (étape 12)

## Fuzzing

`tests/step12_fuzz.rs` génère des programmes aléatoires et abîme les exemples. Chaque programme passe par le lexer, l'analyseur, `vxs check`, la coloration et l'exécution, de deux façons : en dry-run sans aucun droit, et en vrai avec le droit d'écrire seulement dans un dossier temporaire. Aucun plantage n'est toléré.

- CI : 3000 programmes à chaque modification.
- Campagne longue : `VXS_FUZZ=300000 VXS_FUZZ_SEED=777 cargo test --release --test step12_fuzz`. 400 000 programmes ont été essayés sans plantage, après les corrections ci-dessous.

## Failles trouvées et corrigées

| # | Faille | Gravité | Correction | Test |
|---|---|---|---|---|
| 1 | Un code très imbriqué (`((((…` ×50 000) faisait déborder la pile : plantage | Moyenne (déni de service) | L'analyseur limite l'imbrication à 128 niveaux. VXS tourne sur une pile de 256 Mo, les tâches parallèles sur 64 Mo. | `deep_nesting_is_an_error_not_a_crash` |
| 2 | Un emoji ou un accent mal placé faisait planter l'affichage des erreurs et la coloration | Moyenne (plantage) | Les positions sont ramenées au début du caractère. | `error_display_never_cuts_a_character` |
| 3 | `sqlite` : `ATTACH` et `VACUUM INTO` lisaient ou créaient d'autres fichiers sans passer par `needs` | **Haute** (contournement des permissions) | Un contrôle d'autorisation SQLite interdit ATTACH et DETACH. | `sqlite_cannot_open_other_files` |
| 4 | `archive extract` écrivait à travers un lien symbolique déjà présent dans la destination | **Haute** (écriture hors des droits) | Les liens dans le chemin de destination sont refusés, avant toute écriture. | `archive_cannot_write_through_a_link` |
| 5 | `http` suivait les redirections vers n'importe quel site | **Haute** (le web autorisé site par site devenait ouvert) | Les redirections sont suivies à la main, et chaque site doit être autorisé. | `http_redirect_to_another_site_is_refused` |

| 6 | `range -9223372036854775807 9223372036854775807` : la soustraction débordait, la limite de 50 millions était contournée, puis l'allocation faisait planter VXS | Moyenne (plantage) | Calcul en 128 bits ; `range` est un flux, la limite ne s'applique qu'en mémoire ; Ctrl-C et `time` sont vérifiés tous les 4096 éléments | `huge_range_respects_the_time_limit` |
| 7 | Un programme confiné pouvait ouvrir des sockets **UDP** (et donc faire des requêtes DNS ou exfiltrer des données) malgré l'absence de `net` : Landlock ne filtre que le TCP | **Haute** (contournement des permissions) | Filtre seccomp : sans `net`, `socket(AF_INET/AF_INET6/AF_PACKET)` est refusé | `confined_program_cannot_open_network_sockets` |
| 8 | Un programme confiné pouvait utiliser `io_uring`, `ptrace`, `unshare` ou `open_by_handle_at`, qui ouvrent des chemins de contournement du confinement | Moyenne | Ces appels système sont refusés par seccomp | `confined_program_cannot_open_network_sockets` |
| 9 | Sous Windows, `memory` n'était pas appliqué et un programme pouvait lancer d'autres programmes hors de tout contrôle | Moyenne | Job Object : le programme est créé suspendu, enfermé, puis relancé | `confined_program_runs_inside_a_job_object` |
| 10 | Un lien symbolique cassé placé dans un dossier `write` faisait écrire `save` et `cp` hors des droits (par exemple créer `~/.bash_aliases`, donc exécuter du code au prochain terminal). Trouvé par l'audit IA | Critique | Le contrôle des droits suit aussi les liens cassés jusqu'à leur cible | `audit_confinement_01`, `audit_confinement_02` |
| 11 | `vxs undo` restaurait à travers un dossier remplacé par un lien pendant l'exécution, donc écrivait hors des droits du script. Trouvé par l'audit IA | Critique | La corbeille note le dossier réel de chaque chemin ; `undo` refuse si ce dossier a changé | `audit_secrets_09` |
| 12 | Un secret contenant `"` ou `\` restait lisible dans le journal d'audit (échappement JSON), et un script pouvait rendre ses actions illisibles en déclarant comme secret le nom d'un champ. Audit IA | Haute | Masquage valeur par valeur avant la mise en JSON ; les champs du journal ne sont jamais masqués | `audit_secrets_01`, `audit_secrets_05` |
| 13 | Un secret contenant une apostrophe s'affichait en `--dry-run`. Audit IA | Haute | Masqué avant la mise entre apostrophes | `audit_secrets_02` |
| 14 | `save` écrivait en clair un secret réapparu dans la sortie d'un programme. Audit IA | Moyenne | `save` masque les secrets connus dans ce qu'il écrit | `audit_secrets_03` |
| 15 | `reveal` puis `upper`, `split`… affichaient le secret. Audit IA | Haute | Le résultat d'une commande intégrée appliquée à un texte qui contient un secret est lui-même un secret | `audit_secrets_04` |
| 16 | `vxs undo` écrasait un fichier modifié depuis `save --force`/`cp --force` ou `save --append`, et supprimait un dossier modifié à taille égale. Audit IA | Moyenne | Empreinte SHA-256 notée après chaque écriture et sur tout l'arbre d'un dossier ; rien n'est touché si elle a changé | `audit_secrets_06` à `08` |
| 17 | `vxs install`, `add` et `remove` suivaient un lien `vxs_modules` hors du projet. Audit IA | Haute | Un dossier de modules qui est un lien est refusé | `audit_secrets_10` |
| 18 | `--require-trust` ne s'appliquait pas à un script envoyé sur l'entrée standard. Audit IA | Haute | Refusé : il faut passer un fichier | `audit_secrets_11` |
| 19 | Des `$( … )` imbriqués contournaient la limite de 128 niveaux (plusieurs Go de mémoire pour 150 Ko de code) et leur analyse était quadratique. Audit IA | Haute | Les `$( … )` comptent dans la limite ; analyse avec décalage des positions au lieu de recopier le texte | `audit_entrees_01`, `audit_entrees_02` |
| 20 | `time` était ignoré par une requête SQLite sans fin, un serveur web lent et `!prog -> lines` quand le programme écrit sans arrêt. Audit IA | Moyenne | Interruption SQLite par la limite de temps, délai `http` borné par `time`, vérification à chaque ligne reçue | `audit_entrees_03` à `05` |
| 21 | Lire une base SQLite en mode WAL créait `-wal` et `-shm` hors de `write`, même en `--dry-run`. Audit IA | Haute | Sans droit d'écriture ou en simulation, la base est ouverte « immuable » | `audit_entrees_06` |
| 22 | Un nom de fichier contenant des séquences d'échappement pilotait le terminal dans les tableaux. Audit IA | Faible | Caractères de contrôle affichés sous forme visible (`\e`, `\n`) dans les tableaux et records | `audit_entrees_07` |
| 23 | `vxs convert` traduisait en code actif (`rm` compris) les lignes d'un texte entre guillemets sur plusieurs lignes ou d'un document `<<FIN`. Audit IA | Moyenne | Ces lignes restent en commentaire `# À TRADUIRE` | `audit_entrees_08` |
| 24 | Une réponse JSON de 40 Mo ou une ligne géante épuisaient la mémoire. Audit IA | Moyenne | JSON décodé jusqu'à 16 Mo, lignes jusqu'à 64 Mo : au-delà, erreur claire | `audit_entrees_09`, `audit_entrees_10` |
| 25 | `VXS_STRICT=1` et `--require-trust` ne s'appliquaient pas à `vxs -c` (donc `vxs -c "$(cat script)"` contournait tout) ni, pour le mode strict, à l'entrée standard. Testeur d'usage IA (admin) | Haute | Refusés comme un script sans `needs` ou non approuvé ; chaque refus est écrit dans le journal | `mode_strict_et_trust_couvrent_c_et_journal` |
| 26 | Le journal d'audit ne disait pas qui avait lancé quoi : ni utilisateur, ni machine, ni empreinte du script, ni ses droits, et les refus du mode strict et de trust n'y étaient pas. Testeur d'usage IA (admin) | Moyenne | Un événement `run` au début de chaque exécution (utilisateur, uid, machine, chemin absolu, SHA-256, `needs`), refus journalisés, identifiants uniques | `mode_strict_et_trust_couvrent_c_et_journal` |
| 27 | `rm $base/cache --recursive` supprimait tout `$base` : une variable collée à un chemin était coupée en deux arguments. Testeur d'usage IA (admin) | Haute | Une variable collée à un mot (`$base/cache`, `./rel/$v`) donne un seul texte, comme entre guillemets | `variable_collee_a_un_chemin_reste_un_seul_argument` |

## Protections ajoutées (chantier 2)

- **seccomp** (Linux x86_64/arm64) en plus de Landlock, pour tout programme externe d'un script avec `needs` : liste d'appels système refusés (EPERM) et refus des sockets Internet sans `net`. Les appels d'une autre architecture (ABI x32, 32 bits) arrêtent le programme. Le filtre est préparé avant `fork` et installé sans allocation entre `fork` et `exec`.
- **Job Object** (Windows) : création suspendue, limite mémoire, restrictions d'interface (presse-papiers, bureau, paramètres système, arrêt de session). Si le programme ne peut pas être enfermé, il est arrêté avant d'avoir démarré.
- **Corbeille transactionnelle** : `rm`, `mv`, `cp --force`, `save` sont annulables par `vxs undo`. La corbeille est privée (mode 700). Le journal d'une opération est écrit (et synchronisé sur le disque) **avant** l'opération. `undo` n'écrase jamais un fichier recréé ou modifié depuis (empreinte SHA-256).
- **Type `secret`** : masqué (`******`) dans l'affichage, les erreurs, les simulations, le JSON et le journal d'audit. Le masquage repose sur un registre des secrets connus du processus : même un secret passé à un programme externe et réapparu dans sa sortie capturée reste masqué.

## Protections ajoutées (chantier 5)

- **`vxs add`** : git est lancé avec `protocol.ext.allow=never` (le transport `ext::` exécute des commandes), sans invite d'identifiants, sans sous-modules ; une source ou une version commençant par `-` est refusée (injection d'options) ; le nom du module est limité à `[a-z0-9_-]` (pas de `../`). Un module qui contient un lien symbolique est refusé. Rien n'est installé avant l'affichage des droits que le module utilisera et la confirmation.
- **`vxs.lock`** : commit exact et empreinte SHA-256 de tous les fichiers. `vxs install` refuse un contenu différent (dépôt réécrit, étiquette déplacée) ; `vxs modules` signale un module modifié sur le disque.
- **`vxs build`** : le script et ses modules sont lus en mémoire depuis l'exécutable, jamais extraits dans un dossier temporaire (pas de fenêtre pour les remplacer). Le programme garde `needs`, le confinement et l'audit. Comme l'exécutable entier est ce qu'on distribue, il n'est pas soumis à `vxs trust` : c'est lui qu'il faut vérifier (empreinte, signature du système).
- **`vxs convert`** n'exécute rien ; les constructions risquées sont marquées `# DANGER` et les autres jamais devinées.
- **`vxs check`** signale maintenant l'usage du réseau par `http` (`web hôte`, ou `net` si l'adresse est calculée).

## Modules WebAssembly et closures (décembre 2026)

- `wasm` : le module ne reçoit **aucune** fonction de l'hôte ; un module qui en importe une (WASI, fichiers, horloge…) est refusé avant de tourner. Il est validé à la compilation, exécuté par l'interpréteur `wasmi` (pas de compilation à la volée), par tranches de 20 millions d'instructions pour respecter Ctrl-C et `time`. Sa mémoire est limitée par `memory` (au plus 256 Mo), le fichier à 64 Mo, et il faut le droit `read` sur le fichier. Tests : `tests/step27_wasm.rs`.
- Closures `{ |x| … }` : elles copient les variables visibles à leur création et s'exécutent avec les droits du script, jamais d'autres ; leur profondeur d'appel est limitée comme celle des fonctions.
- `--step` lit les réponses sur l'entrée standard : un script lancé en pas à pas ne doit pas aussi lire l'entrée standard.

## Contrôle des tâches (Ctrl-Z, `jobs`, `fg`, `bg`)

- Chaque programme lancé au premier plan du REPL a son propre groupe de processus. Une tâche en arrière-plan qui essaie de lire le clavier est arrêtée par le système (SIGTTIN) : elle ne peut pas voler ce qu'on tape ensuite dans VXS (mot de passe de `secret --ask`, `confirm`…).
- Le changement de groupe est fait avant le filtre seccomp et Landlock : une tâche suspendue puis reprise garde exactement le même confinement, les mêmes droits et la même limite mémoire ; `fg` et `bg` ne lancent rien de nouveau.
- À la sortie, VXS prévient s'il reste des tâches suspendues, puis leur envoie SIGHUP : aucun programme oublié ne reste figé.
- Limite : une tâche en arrière-plan peut encore *écrire* dans le terminal (comme dans bash), donc afficher un faux message ; `jobs` montre ce qui tourne.

## VXS comme shell par défaut

- **Relais vers sh** : seulement pour `vxs -c` lancé par ssh (`SSH_CONNECTION`), sans terminal, et seulement si la commande n'est pas du VXS valide ou appelle un programme serveur de git, scp, rsync ou sftp. Ces commandes ne passent pas par `needs` : c'est sans conséquence, la personne connectée par ssh peut déjà tout lancer avec ses propres droits, mais chaque relais est inscrit au journal d'audit (action `sh`). Hors ssh, ou avec un terminal, une erreur de syntaxe reste une erreur.
- **Connexion** : `/etc/profile` et `~/.profile` sont exécutés par `/bin/sh` exactement comme le ferait bash (mêmes fichiers, mêmes droits) ; ce qu'ils affichent reste visible, un profil bloqué plus de 10 s est abandonné et la session s'ouvre quand même. Seules les variables sont reprises (pas `PWD`, `SHLVL`, `IFS`, `PS1`…).
- **Configuration cassée** : l'erreur est affichée et l'invite s'ouvre quand même ; `vxs --no-config` démarre sans configuration. On n'est jamais enfermé dehors.
- **`vxs chsh`** essaie d'abord une session de connexion et ne change rien si elle échoue ; il affiche la commande pour revenir en arrière ; `sudo` (ajout à `/etc/shells`) et `chsh` demandent eux-mêmes le mot de passe, VXS ne le voit jamais. Chaque étape est au journal d'audit.

## Vérifié et sain

- Les liens symboliques ne permettent pas de lire ni d'écrire hors de `read` et `write` : les chemins sont résolus avant la vérification, liens cassés compris (cette ligne était fausse avant l'audit IA : faille n°10).
- Les archives refusent `../`, les chemins absolus et les entrées de type lien.
- `sqlite` passe les valeurs en paramètres : pas d'injection SQL.
- Les fichiers JSON, YAML et TOML trop imbriqués sont refusés proprement.

## Limites connues

- **Windows :** les fichiers et le réseau des programmes externes ne sont pas confinés par le noyau (le Job Object limite la mémoire et l'interface). AppContainer n'est pas utilisé : il demanderait de lancer les programmes sans `std::process`.
- Les sockets Unix restent permises aux programmes confinés.
- Un secret affiché directement par un programme externe dans le terminal (sortie non capturée) n'est pas masqué.
- Une boucle qui fait grossir une donnée en la recopiant à chaque tour peut être très lente. `time` dans `needs` borne la durée.
- `vxs add` fait confiance au serveur git pour le premier téléchargement : vérifiez la source (le commit et l'empreinte protègent ensuite contre les changements).
- Les droits affichés par `vxs add` sont déduits du code (chemins et adresses écrits en clair) : un chemin calculé n'apparaît pas. Ce sont de toute façon les `needs` du script principal qui s'appliquent.
- Un premier audit par trois sessions IA (même modèle) a trouvé 23 failles, toutes corrigées (n° 10 à 24). Un audit par d'autres IA ou par une personne extérieure reste utile avant une diffusion large.
- Le journal d'audit appartient à l'utilisateur : il peut le modifier, et `VXS_AUDIT_LOG` le déplace. Il sert à savoir ce qu'un script a fait, pas à surveiller un utilisateur qui voudrait cacher ses actions ; un journal système (journald) que l'utilisateur ne peut pas changer est prévu après la 1.0.
- Une base SQLite ouverte sans droit d'écriture est lue « immuable » : les données encore dans son fichier `-wal` n'apparaissent pas.

## Audit externe

Le cahier des charges d'un audit par un comité de trois IA (périmètre, promesses à casser, règle « une faille = un test qui la prouve », format du rapport) est dans [docs/audit/cahier-des-charges.md](docs/audit/cahier-des-charges.md).

## Signaler une faille

**Ne l'ouvrez pas dans une issue publique.** Utilisez le signalement privé de
GitHub : onglet **Security** du dépôt, puis **Report a vulnerability**. Seuls
les mainteneurs voient le message.

Indiquez la version (`vxs -V`), le système, et si possible un script court qui
montre le problème. Une faille confirmée est corrigée dans une version
corrective, documentée dans ce fichier et signalée en tête du CHANGELOG.

## `setenv` et erreurs `http` (décembre 2026)

- `setenv NOM valeur` modifie l'environnement des programmes lancés ensuite. Dans un script confiné (`needs`), le nom doit être déclaré par `env NOM`, et `PATH`, `LD_*`, `DYLD_*` sont toujours refusés : sinon un script autorisé à lancer `git` pourrait faire exécuter un autre programme sous ce nom, ou charger une bibliothèque piégée. Les noms sont limités à `[A-Za-z0-9_]` et les valeurs ne contiennent pas d'octet nul.
- Une réponse `http` en erreur (code ≥ 400) ne recopie plus le début du corps dans le message : ce message va dans le journal d'audit, et une réponse peut contenir un jeton. Le corps reste disponible dans `$err.body`.
- Par ssh, une commande écrite pour sh est maintenant confiée à `/bin/sh` même quand elle se lit aussi en VXS (`a && b`, `cmd > f`). Avant, elle était lue en VXS avec un autre sens : `test -d /x || rm …` passait `||` en argument et réussissait sans rien faire. Ce relais ne donne aucun droit de plus (le compte ssh peut déjà lancer `sh -c`), reste limité aux connexions ssh sans terminal, et chaque commande relayée est inscrite au journal d'audit.
