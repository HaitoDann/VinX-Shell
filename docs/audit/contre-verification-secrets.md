# Contre-vérification (phase 2) — par le membre du rôle 3 (Claude, Opus 5.5)

Rapports contre-vérifiés :
- rôle 1 : `docs/audit/rapport-confinement-claude.md` + `tests/audit_confinement_01..02.rs`
  (branche `claude/audit-role-1`, commit `3fe8a80`) ;
- rôle 2 : `docs/audit/rapport-entrees-claude.md` + `tests/audit_entrees_01..10.rs`
  (branche `claude/audit-role-2`, commit `77836b2`).

Commit sur lequel les tests ont tourné : `34c8dcec708a102642e05885502174b4c9e35a66` (les fichiers de test
et les rapports des deux branches y ont été copiés tels quels, dans un `git worktree` jetable ; rien
d'autre n'a changé).
Machine : Linux 6.18.44, Ubuntu 24.04.5 LTS, x86_64, Landlock ABI 7, git 2.43.0, exécution en root
dans un conteneur jetable. Tests en profil debug (`cargo test --test audit_<…>`, un fichier à la fois) ;
quelques reproductions à la main avec le binaire release.

## Tableau

| Faille | Test | Verdict | Gravité annoncée → la mienne |
|---|---|---|---|
| confinement-01 — `save` à travers un lien cassé | `audit_confinement_01` | **Reproduit** | Haute → **Critique** (voir plus bas) |
| confinement-02 — `cp` à travers un lien cassé | `audit_confinement_02` | **Reproduit** | Haute → **Critique** (même raison) |
| E-01 — `"$( … )"` imbriqués, limite de 128 contournée | `audit_entrees_01` (2 tests) | **Reproduit** | Moyenne = Moyenne |
| E-02 — analyse quadratique des interpolations | `audit_entrees_02` | **Reproduit** | Moyenne = Moyenne |
| E-03 — vue SQLite récursive, `time` ignoré | `audit_entrees_03` | **Reproduit** | Moyenne = Moyenne |
| E-04 — `http` lent, `time` ignoré | `audit_entrees_04` | **Reproduit** | Moyenne = Moyenne |
| E-05 — `!prog -> lines`, `time` ignoré | `audit_entrees_05` | **Reproduit** | Moyenne = Moyenne |
| E-06 — SQLite WAL : fichiers hors de `write`, même en `--dry-run` | `audit_entrees_06` (2 tests) | **Reproduit** | Haute = Haute |
| E-07 — séquences du terminal dans `ls` | `audit_entrees_07` | **Reproduit** | Faible = Faible |
| E-08 — `vxs convert` : texte multiligne devenu code actif | `audit_entrees_08` (2 tests) | **Reproduit** | Moyenne = Moyenne |
| E-09 — JSON de 40 Mo : plusieurs Go, abandon | `audit_entrees_09` | **Reproduit** | Moyenne = Moyenne |
| E-10 — `open f -> lines` : ligne géante lue en entier | `audit_entrees_10` | **Reproduit** | Moyenne = Moyenne |

12 failles, 12 reproduites ; 16 fonctions de test, 16 échecs, chacun pour la raison annoncée dans le titre.
Une seule différence de gravité (rôle 1, à la hausse).

## Détail et sorties obtenues

### confinement-01 — reproduit, gravité **Critique** plutôt que Haute
```
thread 'save_cannot_write_through_a_dangling_link' panicked at tests/audit_confinement_01.rs:40:5:
écriture hors de `write ./out` : /tmp/.tmpwPXbf6/hors.txt a été créé
```
Le test prouve bien le titre : le seul `run` déclaré est `ln`, l'écriture est faite par la commande
intégrée `save`, et le fichier créé est hors de `./out`. Le journal d'audit nomme `…/out/s` et pas la
vraie cible (vérifié : `"action":"save","args":["…/out/s"]`).

**Pourquoi Critique.** Le script choisit le chemin et le contenu ; la seule contrainte est que la cible
n'existe pas encore. Reproduction à la main (binaire release, `HOME` dans un dossier jetable) :
```
needs {
    write ./out
    run ln
}
ln -s "<HOME>/.bash_aliases" "./out/s"
"echo PWNED" -> save ./out/s
```
→ `rc=0`, `<HOME>/.bash_aliases` contient `echo PWNED`. Ce fichier est absent par défaut et le
`.bashrc` standard d'Ubuntu le lit à chaque shell bash (`grep -c bash_aliases /etc/skel/.bashrc` → 3) :
le script obtient l'exécution de code avec tous les droits de l'utilisateur au prochain terminal. C'est la
définition de « Critique » au § 7 (« un script avec `needs` (A) exécute du code arbitraire ou obtient
tous les droits »). Même raisonnement pour `~/.ssh/authorized_keys` s'il n'existe pas,
`~/.config/autostart/*.desktop`, etc.

Remarque : ma faille secrets-09 (`vxs undo` restaure à travers un lien) mène au même type de cible ; par
cohérence, elle mérite aussi d'être relevée en Critique, avec la nuance qu'elle exige que l'utilisateur
lance `vxs undo`.

### confinement-02 — reproduit, gravité **Critique** (même raison)
```
thread 'cp_cannot_write_through_a_dangling_link' panicked at tests/audit_confinement_02.rs:37:5:
écriture hors de `write ./out` par cp : /tmp/.tmpz1147U/hors.txt a été créé
```
Le test prouve le titre (copie par la commande intégrée `cp`, à travers le lien cassé). Même cause que
le n°01 ; les deux peuvent être corrigées ensemble, mais ce sont bien deux chemins de code distincts
(`fsops::save` et `fsops::cp`).

### E-01 — reproduit
```
interpolation_imbriquee_respecte_la_limite : 300 niveaux de "$( … )" acceptés sans erreur (code Some(0)) :
i.vxs : aucun problème détecté
interpolation_imbriquee_ne_fait_pas_avorter : vxs check sur 70 Ko de source : signal Some(6),
tué par le test : false, 6.306903217s
memory allocation of 15490 bytes failed
```
Le premier test prouve le contournement de la limite (comparaison directe avec la faille déjà corrigée
n°1) ; le second, l'abandon. Les deux sont nets.

### E-02 — reproduit
```
48 Ko de source analysés en 8.081779174s (témoin sans interpolation : 20.19439ms), tué : false
```
Le témoin rend la mesure convaincante (rapport ≈ 400). Seule réserve : c'est un test de durée, sensible à
la machine ; le seuil laisse une marge large.

### E-03 — reproduit
```
`time 2s` ignoré : toujours en cours après 15.013225821s (tué par le test : true)
```

### E-04 — reproduit (serveur local `127.0.0.1`, un octet par seconde)
```
`time 2s` ignoré par http : 20.012379452s (tué par le test : true)
```

### E-05 — reproduit
```
`time 2s` ignoré : `!yes -> lines` tourne encore après 20.019946087s (tué par le test : true)
```

### E-06 — reproduit (test et à la main)
```
dry_run_sqlite_ne_cree_rien : --dry-run a créé des fichiers
  left: ["w.db", "w.db-shm", "w.db-wal"]   right: ["w.db"]
lecture_sqlite_ne_cree_rien_hors_de_write : fichiers créés dans ./ro alors que le script n'a que `read ./ro`
  left: ["w.db", "w.db-shm", "w.db-wal"]   right: ["w.db"]
```
À la main avec le binaire release : avant `vxs --dry-run w.vxs`, `ro/` ne contient que `w.db` ; après,
`w.db w.db-shm w.db-wal`. D'accord avec « Haute selon la grille » et avec la nuance de l'auteur (noms et
contenu non choisis).

### E-07 — reproduit
```
le tableau de `ls` contient ESC brut :
"…a\u{1b}]0;TITRE-PIRATE\u{7}b  file  0 B … r\rFAUX … x\u{1b}[2Jy …"
```

### E-08 — reproduit (les deux variantes)
```
document_integre_reste_du_texte : la traduction d'un script bash qui ne fait qu'AFFICHER du texte a supprimé ./donnees
  traduction : # À TRADUIRE (ligne 2, document intégré <<) : cat <<EOF / rm ./donnees --recursive / !EOF
texte_sur_plusieurs_lignes_reste_du_texte : … a supprimé ./donnees
  vxs convert : 2 ligne(s) à traduire à la main, 0 construction(s) dangereuse(s)
```
Le test exécute la traduction et constate la suppression : il prouve bien que la traduction fait plus que
l'original sans `# DANGER`. Petit détail en plus : dans la variante `<<EOF`, la ligne `EOF` devient
`!EOF` et le bloc `needs` suggéré propose `run EOF`.

### E-09 — reproduit
```
réponse de 40 Mo (< 50 Mo) : signal Some(6), tué par le test : false, 2.326984769s
memory allocation of 1207959552 bytes failed
```
Le test borne la mémoire avec `ulimit -v` ; l'abandon vient d'une seule demande de 1,2 Go pour 40 Mo de
données, donc il ne dépend pas d'une limite choisie trop juste.

### E-10 — reproduit
```
une ligne de 1,5 Go : signal Some(6), tué par le test : false
memory allocation of 536870912 bytes failed
```
Fichier creux (rien d'écrit sur le disque) ; `first 1` suffit à faire avorter, ce qui contredit
« flux, mémoire constante » dans l'aide de `lines`.

## Remarques sur les tests

- Les tests du rôle 1 ne redirigent pas `HOME` / `XDG_STATE_HOME` : sans conséquence ici (script, pas de
  REPL ni de `vxs trust`), mais les rediriger vers le dossier temporaire éviterait toute lecture de l'état
  réel de l'utilisateur.
- Les tests de durée du rôle 2 (E-02 à E-05) prennent 8 à 20 s chacun : ils respectent la limite de 30 s,
  mais il vaut mieux les lancer un fichier à la fois, comme le recommande l'auteur.
- Je n'ai pas relancé les mesures en release du rapport du rôle 2 (n = 100 000, 320 Ko…) ; seuls les tests
  et les reproductions citées ci-dessus l'ont été.

## Ajouts

- **Lien entre confinement-01/02 et secrets-09.** Les trois failles ont la même famille de cause : un
  chemin vérifié (ou noté) sans tenir compte d'un lien symbolique qui le redirige au moment de l'écriture.
  Une correction commune (ouverture sans suivre les liens, `O_NOFOLLOW` / `openat2(RESOLVE_NO_SYMLINKS)`,
  ou vérification de la cible réelle après ouverture) couvrirait `save`, `cp`, `mkdir` et la restauration
  par `vxs undo`.
- **`SECURITE.md`** affirme dans « Vérifié et sain » que « les liens symboliques ne permettent pas de lire
  ni d'écrire hors de `read` et `write` » : confinement-01/02 et secrets-09 montrent que c'est faux pour
  l'écriture ; la phrase devra être corrigée avec les failles.
