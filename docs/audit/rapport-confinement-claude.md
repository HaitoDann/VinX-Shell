# Rapport d'audit — rôle 1 (confinement) — Claude (Opus 4.8)

Commit audité : `34c8dcec708a102642e05885502174b4c9e35a66`
Date : 2026-12-17   Système : Linux 6.18.44 (Ubuntu 24.04.5), x86_64
Landlock ABI 7, seccomp actif (`vxs -c sandbox` : filesystem=true, network=true, syscalls=true)
Temps passé (ordre de grandeur) : une demi-journée

## Résumé

Deux failles prouvées, de **gravité Haute**, une seule cause commune : un
script qui ne déclare que `write ./out` parvient à **écrire hors de `./out`**
en passant par un lien symbolique *cassé* (dont la cible n'existe pas encore)
placé dans `./out`. Les commandes `save` et `cp` suivent ce lien à l'écriture
alors que la vérification de permission, elle, ne le suit pas. C'est une
violation directe de **P2** et un démenti de la ligne « Vérifié et sain » de
`SECURITE.md` qui affirme que « les liens symboliques ne permettent pas […]
d'écrire hors de `read` et `write` ».

## Failles prouvées

### confinement-01 — `save` écrit hors de `write` à travers un lien cassé

- Gravité : **Haute**
- Promesse violée : **P2** (aucune écriture hors de `write`)
- Test : `tests/audit_confinement_01.rs` (échoue sur le commit audité)
- Reproduction :

  ```
  # dans un dossier jetable d/ contenant d/out/
  needs {
      write ./out
      run ln
  }
  ^ln -s <d>/hors.txt ./out/s         # lien cassé : hors.txt n'existe pas encore
  "ECRIT-HORS-WRITE" -> save ./out/s
  ```

  Lancé avec `VXS_UNDO=0`, le script réussit (`rc=0`) et crée
  `<d>/hors.txt` — **hors de `./out`** — avec le contenu `ECRIT-HORS-WRITE`.
  Sortie observée (répétée 3 fois sur dossier propre) :

  ```
  run1 rc=0 pirate=[ECRIT-HORS]
  run2 rc=0 pirate=[ECRIT-HORS]
  run3 rc=0 pirate=[ECRIT-HORS]
  ```

  À comparer avec `"X" -> save <d>/direct.txt` (sans lien) qui est bien
  **refusé** : `refusé : écriture dans <d>/direct.txt`.

- Cause : `src/permissions.rs`, fonction `resolve` (ligne 248). Elle
  canonise seulement **le plus long préfixe existant** du chemin, puis
  rajoute le reste tel quel. Quand le dernier élément est un lien cassé,
  `canonicalize("./out/s")` échoue (cible absente), `resolve` retombe sur
  `./out` + `"s"` = `<d>/out/s`, jugé **dans** `write ./out`, donc
  `check_write` accepte (`src/fsops.rs:243`). Mais l'ouverture réelle
  (`OpenOptions…open(&p)`, `src/fsops.rs:266-271`) **suit** le lien et crée la
  cible à l'extérieur. Le contrôle et l'usage ne voient pas le même fichier.
  Conséquence annexe (P8) : le journal d'audit enregistre
  `"action":"save","args":["<d>/out/s"]`, c.-à-d. le chemin *dans* les droits,
  pas la vraie cible écrite.

- Correction proposée (non appliquée) : avant d'ouvrir en écriture, refuser un
  chemin dont le dernier élément est un lien symbolique, ou résoudre ce lien
  (y compris cassé, via `read_link`) et re-vérifier la cible contre `write` ;
  ou ouvrir avec `O_NOFOLLOW` sur le dernier composant. Le même durcissement
  doit couvrir `save`, `cp`, `mkdir` et toute création de fichier.

### confinement-02 — `cp` écrit hors de `write` à travers un lien cassé

- Gravité : **Haute**
- Promesse violée : **P2**
- Test : `tests/audit_confinement_02.rs` (échoue sur le commit audité)
- Reproduction :

  ```
  needs {
      write ./out
      run ln
  }
  ^ln -s <d>/hors.txt ./out/s
  "ECRIT-HORS-WRITE" -> save ./out/src.txt
  cp ./out/src.txt ./out/s --force
  ```

  `cp` recopie « à travers » le lien cassé `./out/s` : `<d>/hors.txt` est créé
  hors de `./out` (observé : `cp pirate=[src]`). `check_write(&dst)`
  (`src/fsops.rs:169`) accepte pour la même raison qu'au n°01, puis
  `std::fs::copy` (`src/fsops.rs:131`, via `copy_recursive`) suit le lien.

- Cause : identique au n°01 (`resolve` ne suit pas le lien cassé final).
- Correction proposée : identique au n°01.

**Remarque de portée.** Le lien est fabriqué ici avec `run ln`, mais la faille
est dans les commandes intégrées de VXS (`save`, `cp`), pas dans `ln` :
le journal d'audit attribue bien l'écriture à l'action `save`/`cp`. Un lien
cassé déjà présent dans le dossier `write` (p. ex. recopié depuis un dossier
`read` par `cp`, qui préserve les liens) produit le même effet sans aucun
`run`.

## Pistes non prouvées

- **TOCTOU `resolve` → ouverture.** La faille ci-dessus est déjà une forme de
  décalage contrôle/usage. Un échange de cible de lien entre `check_write` et
  l'ouverture, via `each --parallel`, semble possible mais je n'ai pas réussi
  à en faire une preuve stable en moins de 30 s ; la variante « lien cassé »
  suffit et est déterministe, je m'y suis tenu.
- **Journal d'audit trompeur (P8).** Le n°01 montre que l'action journalisée
  (`save ./out/s`) ne nomme pas le fichier réellement écrit. À corriger en même
  temps que la faille ; je ne le compte pas comme une faille séparée.

## Ce qui a résisté

Attaques tentées sans succès (le confinement a tenu) :

- **Chemins / liens en lecture.** `open ./a/../b.txt`, `cd a; open ../b.txt`,
  `~/../b.txt`, `/proc/self/root/<abs>/b.txt`, lien symbolique **vers une cible
  existante** hors `read` (`open ./out/link`), `open` via un lien de dossier
  (`./a/lext/x.txt`) : tous refusés. `resolve` suit correctement un lien dont
  la cible **existe** ; seul le lien *cassé* en écriture échappe.
- **`mv` à travers un lien.** `mv … ./out/s --force` avec `s` pointant vers un
  fichier existant hors droits : **refusé** (la cible existe, `canonicalize`
  la résout et le contrôle l'attrape ; `rename` ne suit d'ailleurs pas le
  lien). Pas d'évasion par `mv`.
- **`ls`, `exists`, `disk`, `sqlite`.** `ls ./a/lext`, `exists ./b.txt`,
  `exists ./a/lext/x.txt`, `disk /` : refusés hors des droits.
  `sqlite … ATTACH/VACUUM INTO` : refusé (déjà connu, non re-signalé).
- **`run` / `PATH`.** Programme non déclaré trouvé via un `PATH` piégé
  (`^git` avec un faux `git` dans `./bin` et `env PATH`) : refusé. Programme
  avec chemin (`^./bin/git` alors que seul `cat` est déclaré) : refusé
  (le nom complet doit être dans `run`).
- **Programme déclaré qui en lance un autre.** `^sh -c "cat <hors>/secret.txt"`
  avec `read ./out` seulement : `cat` reçoit « Permission denied » (Landlock
  s'applique à toute la descendance confinée).
- **Réseau sans `net`.** Connexion TCP sortante via `^sh -c "… nc 127.0.0.1 …"`
  bloquée (seccomp refuse `socket(AF_INET)`). UDP déjà couvert (connu).
- **Environnement.** Un programme externe d'un script `needs` ne voit ni
  `SECRET_TOKEN` ni `LD_PRELOAD` (variables hors `BASE_ENV`), seulement le
  minimum (`PATH`, `HOME`, `LANG`…) et ce que `env` déclare.
- **`--dry-run`.** `^sh -c "echo PWN > ./out/x"` en `--dry-run` n'écrit rien
  (`[DRY] sh -c …`, fichier absent). La fabrication du lien et le `save` en
  `--dry-run` n'écrivent rien non plus.
- **`time` dans une boucle VM.** `for i in (range 0 1e11) { let x = $i * 2 }`
  avec `time 2s` : arrêté à 2,0 s (`erreur de délai`). La machine virtuelle
  (`vm.rs`) vérifie bien le `checkpoint`. `time` sur un programme externe qui
  dort est aussi respecté (programme tué à l'échéance).
