# Contre-vérification (phase 2, § 9) — par le membre « confinement » (rôle 1)

Auteur : Claude (Opus 4.8)   Date : 2026-12-17
Commit vérifié : `34c8dcec708a102642e05885502174b4c9e35a66`
Système : Linux 6.18.44, Ubuntu 24.04.5 LTS, x86_64, Landlock ABI 7, git 2.43.0

Méthode : les fichiers de test des branches `claude/audit-role-2` et
`claude/audit-role-3` ont été placés dans l'arbre de travail au-dessus du
commit audité (le `src/` de ma branche est **identique** à `34c8dce` —
`git diff --quiet 34c8dce HEAD -- src/` ne renvoie rien), puis chaque test a
été lancé isolément avec `cargo test [--release] --test <fichier>
--no-fail-fast`. Pour chaque faille je note : **reproduit** / **non
reproduit** / **reproduit, gravité différente**, et si le test prouve bien ce
que son titre annonce. Le code applicatif n'a pas été modifié.

Convention de verdict : un test qui **échoue** sur `34c8dce` prouve la faille
(il décrit le bon comportement, que le code viole) — c'est donc « reproduit ».

---

## Rôle 2 — entrées hostiles (`tests/audit_entrees_*.rs`)

| # | Verdict | Gravité | Le test prouve-t-il le titre ? |
|---|---|---|---|
| E-01 | **Reproduit** (release) | Moyenne — d'accord | Oui |
| E-02 | **Reproduit en debug, non reproduit en release** | Moyenne — voir note | Oui (en debug) |
| E-03 | **Reproduit** | Moyenne — d'accord | Oui |
| E-04 | **Reproduit** | Moyenne — d'accord | Oui |
| E-05 | **Reproduit** | Moyenne — d'accord | Oui |
| E-06 | **Reproduit** | Haute — d'accord | Oui |
| E-07 | **Reproduit** | Faible — d'accord | Oui |
| E-08 | **Reproduit** | Moyenne — d'accord | Oui |
| E-09 | **Reproduit** | Moyenne — d'accord | Oui |
| E-10 | **Reproduit** | Moyenne — d'accord | Oui |

**E-01** — `audit_entrees_01` : 2 fonctions, les deux échouent (0.85 s). La
limite d'imbrication n'est pas appliquée aux `"$( … )"` ; `vxs check` accepte
300 niveaux et un fichier imbriqué fait avorter l'allocation. Reproduit.

**E-02** — `audit_entrees_02` : échoue en **debug** (6.73 s, seuil 5 s) ;
**passe en release** (0.35 s, bien sous 5 s). Le coût quadratique de l'analyse
des interpolations est réel (confirmé par E-01), mais le seuil de 5 s choisi
par le test n'est franchi qu'avec le binaire debug. Verdict : reproduit, mais
dépendant du profil — à corriger en même temps que E-01 (même cause,
`src/parser.rs:53-54`). Je suggère pour la phase 3 un seuil indépendant du
profil (comparer le rapport de durée témoin/piégé plutôt qu'une durée absolue).

**E-03 / E-04 / E-05** — `time` ignoré par une requête SQLite sans fin
(15 s écoulées avec `time 2s`), par `http` vers un serveur lent (20 s), et par
`!prog -> lines` (20 s). Les trois échouent, c.-à-d. VXS tourne toujours bien
au-delà de la limite. Reproduits. (Ces trois rejoignent ma propre observation :
`time` est respecté dans la boucle VM et pour un programme capturé, mais pas
sur ces chemins d'attente — cohérent.)

**E-06** — `audit_entrees_06` : 2 fonctions, les deux échouent. Une lecture
d'une base SQLite en mode WAL avec seulement `read ./ro` crée `w.db-shm` et
`w.db-wal` dans `./ro`, et **aussi en `--dry-run`** :
```
left: ["w.db", "w.db-shm", "w.db-wal"]   right: ["w.db"]
```
Gravité Haute : d'accord (écriture hors `needs` + `--dry-run` qui modifie,
grille § 7). **Recoupement avec mon rôle** : c'est la même famille que mes
confinement-01/02 (le processus VXS lui-même n'étant pas confiné par Landlock,
une écriture qui échappe au contrôle de `needs` atterrit hors des droits).
L'impact est plus faible ici (noms et contenu imposés par SQLite), mais la
promesse P2/P7 est bien violée. Reproduit.

**E-07** — `audit_entrees_07` : le tableau de `ls` contient des octets ESC
bruts (`\u{1b}]0;TITRE-PIRATE\u{7}`, `\u{1b}[2J`, `\r`) issus de noms de
fichiers. Reproduit. Faible : d'accord.

**E-08** — `audit_entrees_08` : 2 fonctions échouent. La traduction `vxs
convert` d'un script bash qui ne fait qu'**afficher** du texte (chaîne
multiligne, document `<<EOF`) produit un `rm … --recursive` actif, non marqué
`# DANGER` ; après exécution de la traduction, `./donnees` a disparu.
Reproduit. Moyenne : d'accord.

**E-09 / E-10** — épuisement mémoire sous `ulimit -v` : une réponse JSON de
40 Mo (sous la limite de 50 Mo) et une ligne géante lue par `open … -> lines`
(annoncé « mémoire constante ») font avorter l'allocation. Les deux échouent.
Reproduits. Moyenne : d'accord.

---

## Rôle 3 — secrets, traces, chaîne d'approvisionnement (`tests/audit_secrets_*.rs`)

| # | Verdict | Gravité | Le test prouve-t-il le titre ? |
|---|---|---|---|
| secrets-01 | **Reproduit** | Haute — d'accord | Oui |
| secrets-02 | **Reproduit** | Moyenne — d'accord | Oui |
| secrets-03 | **Reproduit** | Haute — d'accord | Oui |
| secrets-04 | **Reproduit** | Faible — d'accord | Oui |
| secrets-05 | **Reproduit** | Moyenne — d'accord | Oui |
| secrets-06 | **Reproduit** | Moyenne — d'accord | Oui |
| secrets-07 | **Reproduit** | Moyenne — d'accord | Oui |
| secrets-08 | **Reproduit** | Moyenne — d'accord | Oui |
| secrets-09 | **Reproduit** | Haute — d'accord | Oui |
| secrets-10 | **Reproduit** | Haute — d'accord | Oui |
| secrets-11 | **Reproduit** | **Reproduit, gravité différente** | Oui |

**secrets-01** — le journal contient le secret, échappé JSON mais trivialement
décodable :
`"args":["echo","Mot\"De\\Passe-42"]`. Reproduit. Haute : d'accord (P8/P9,
secret en clair dans un journal).

**secrets-02** — en `--dry-run`, un secret contenant une apostrophe apparaît
en clair (`[DRY] echo 'l'\''arbre-SECRET-42'`). Reproduit. (Je confirme par
ailleurs le « ce qui a résisté » du rôle 3 : avec `"`, `\` ou une tabulation,
le masquage tient ; seule l'apostrophe casse, à cause de `quote()`.)

**secrets-03** — `save ./out/trace.txt` écrit en clair un secret réapparu dans
une sortie de programme capturée : `connexion avec motdepasse42`. Reproduit.
Haute : d'accord (P9 cite explicitement « fichiers écrits par `save` »).

**secrets-04** — `reveal -> upper` / `-> split` affiche le secret. Reproduit.
Faible : d'accord (il faut que le script appelle `reveal` lui-même).

**secrets-05** — un `secret '","'` casse la structure JSON du journal ; les
actions suivantes deviennent illisibles pour un lecteur JSON Lines. Reproduit.
Moyenne : d'accord (P8, action absente du journal pour tout relecteur).

**secrets-06 / 07 / 08** — `vxs undo` écrase/supprime/tronque un fichier ou un
dossier modifié depuis, alors que `SECURITE.md` promet le contraire
(empreinte SHA-256). Détail observé :
- 06 : fichier remis à `version 1` par-dessus le travail de l'utilisateur ;
- 07 : dossier supprimé car l'empreinte d'un dossier ignore le contenu à
  taille égale (`left: None`) ;
- 08 : fichier tronqué (`"NOUVEA"`) car seule la taille est comparée.
Reproduits. Moyenne : d'accord (P10).

**secrets-09** — `vxs undo` restaure à travers un lien posé par un script
confiné : « undo a écrit hors de `write ./out`, à travers un lien posé par le
script ». Reproduit. Haute : d'accord. **Recoupement avec mon rôle** : même
famille que mes confinement-01/02 (parent devenu un lien non revérifié). Ici
c'est `undo`, lancé ensuite avec tous les droits de l'utilisateur, qui réalise
l'écriture hors des `write` du script — donc P10 et, par rebond, P2.

**secrets-10** — `vxs install` suit un lien `vxs_modules` et efface/écrit hors
du projet : « vxs install a effacé un dossier hors du projet ». Reproduit.
Haute : d'accord (P12). Le test utilise un dépôt git local (git 2.43.0 présent,
pas de réseau) et échoue bien (il ne s'est pas auto-ignoré).

**secrets-11** — `--require-trust` est contourné par l'entrée standard
(`vxs --require-trust < s.vxs` exécute `EXECUTE-SANS-VALIDATION`). Reproduit.
**Gravité différente** : l'auteur la classe Moyenne (l'attaquant D ne choisit
pas comment le script est lancé) ; la grille du § 7 classe « `--require-trust`
contourné » en **Haute**. Conformément au § 9 (« les désaccords de gravité
sont tranchés en faveur de la plus haute »), je retiens **Haute** pour la
synthèse. Le test, lui, prouve bien le contournement.

---

## Bilan de la contre-vérification

- **Rôle 2** : 10 failles, **toutes reproduites**. Une seule réserve : E-02
  n'atteint son seuil de temps qu'en profil **debug** (le défaut quadratique
  est réel mais sous le seuil en release) ; à requalifier avec un seuil
  indépendant du profil, sans remettre en cause la faille (même cause qu'E-01).
- **Rôle 3** : 11 failles, **toutes reproduites**. Un seul désaccord de
  gravité : secrets-11, que je remonte de Moyenne à **Haute** selon la règle
  du § 9.
- **Tous les tests prouvent bien ce que leur titre annonce** (vérifié sur les
  messages d'assertion).
- **Recoupements avec le rôle 1 (confinement)** : E-06 (SQLite WAL) et
  secrets-09 (undo à travers un lien) appartiennent à la même famille que mes
  findings confinement-01/02 — écriture qui atterrit hors des chemins `write`
  parce qu'un lien symbolique est suivi là où le contrôle ne le suit pas, ou
  parce que le processus VXS lui-même n'est pas confiné. Un correctif commun
  (résoudre/refuser les liens sur le dernier composant **et** les parents,
  côté `save`/`cp`/`undo`/`sqlite`) couvrirait plusieurs de ces failles.

Chaque faille reproduite ici l'a été par au moins deux membres (son auteur et
moi), donc **retenue** au sens du § 9.
