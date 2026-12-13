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

## Vérifié et sain

- Les liens symboliques ne permettent pas de lire ni d'écrire hors de `read` et `write` : les chemins sont résolus avant la vérification.
- Les archives refusent `../`, les chemins absolus et les entrées de type lien.
- `sqlite` passe les valeurs en paramètres : pas d'injection SQL.
- Les fichiers JSON, YAML et TOML trop imbriqués sont refusés proprement.

## Limites connues

- **Windows :** pas de confinement des programmes externes par le noyau (voir le README).
- Une boucle qui fait grossir une donnée en la recopiant à chaque tour peut être très lente. `time` dans `needs` borne la durée.
- Cette relecture a été faite par l'auteur du code. Un audit par une personne extérieure reste nécessaire avant une diffusion large.
