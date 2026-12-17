# Contre-vérification (phase 2) — par le membre du rôle 2 (entrées hostiles)

Vérificateur : Claude (Opus 5.5), auteur de `rapport-entrees-claude.md`
Commit vérifié : `34c8dcec708a102642e05885502174b4c9e35a66`. Le dossier
`src/` de ma branche est identique à ce commit : `git diff 34c8dce -- src`
est vide.
Date : 2026-12-17   Système : Linux 6.18.44 x86_64, Ubuntu 24.04.5,
Landlock ABI 7, cargo 1.97.0, profil `test` (debug), exécuté en root dans un
conteneur jetable.

Rapports vérifiés :
- rôle 1 : `docs/audit/rapport-confinement-claude.md` et
  `tests/audit_confinement_0{1,2}.rs` (branche `claude/audit-role-1`,
  commit `3fe8a80`) ;
- rôle 3 : `docs/audit/rapport-secrets-claude.md` et
  `tests/audit_secrets_01..11.rs` (branche `claude/audit-role-3`, commit
  `a43b619`).

Méthode : j'ai récupéré les fichiers de test sans les modifier
(`git checkout origin/claude/audit-role-N -- tests/…`). J'ai lancé chaque
test seul, avec `cargo test -q --test <nom> -- --test-threads=1`. J'ai
vérifié que le message d'échec est bien celui de la faille et pas d'une
préparation ratée, puis j'ai lu le code de chaque test pour vérifier qu'il
prouve son titre. Je n'ai pas recopié ces tests sur ma branche : ils restent
sur celles de leurs auteurs.

## Résultat

13 failles vérifiées : **13 reproduites**. Pour 2 d'entre elles, je propose
une remarque de gravité (secrets-03, secrets-09) sans changer le classement,
et pour confinement-01, j'ajoute une variante qui élargit la portée.

| Faille | Test | Résultat | Gravité annoncée | Avis |
|---|---|---|---|---|
| confinement-01 | `audit_confinement_01` | **reproduit** | Haute | Haute, portée plus large (voir ci-dessous) |
| confinement-02 | `audit_confinement_02` | **reproduit** | Haute | Haute |
| secrets-01 | `audit_secrets_01` | **reproduit** | Haute | Haute |
| secrets-02 | `audit_secrets_02` | **reproduit** | Moyenne | Moyenne |
| secrets-03 | `audit_secrets_03` | **reproduit** | Haute | Haute selon la grille (remarque) |
| secrets-04 | `audit_secrets_04` | **reproduit** | Faible | Faible |
| secrets-05 | `audit_secrets_05` | **reproduit** | Moyenne | Moyenne |
| secrets-06 | `audit_secrets_06` | **reproduit** | Moyenne | Moyenne |
| secrets-07 | `audit_secrets_07` | **reproduit** | Moyenne | Moyenne |
| secrets-08 | `audit_secrets_08` | **reproduit** | Moyenne | Moyenne |
| secrets-09 | `audit_secrets_09` | **reproduit** | Haute | Haute (remarque) |
| secrets-10 | `audit_secrets_10` | **reproduit** | Haute | Haute |
| secrets-11 | `audit_secrets_11` | **reproduit** | Moyenne | Moyenne (d'accord avec la baisse) |

## Détail

### Rôle 1 — confinement

**confinement-01 — `save` écrit hors de `write` à travers un lien cassé : reproduit.**
Sortie obtenue :
```
thread 'save_cannot_write_through_a_dangling_link' panicked at tests/audit_confinement_01.rs:40:5:
écriture hors de `write ./out` : /tmp/.tmp8PxAre/hors.txt a été créé
stdout=
stderr=
```
Le test prouve bien son titre : la cible est hors de `./out`, le script ne
déclare que `write ./out` et `run ln`, et le fichier est créé.
**La portée est plus large que ce qu'annonce le rapport.** `run ln` n'est pas
nécessaire. Un lien cassé déjà présent dans le dossier suffit, par exemple
venu d'un dossier reçu ou d'un dépôt git cloné (attaquant C). Vérifié à la
main, sans aucun `run` :
```
$ ln -s "$PWD/hors.txt" out/s
$ cat s.vxs
needs {
    write ./out
}
"PAR-UN-LIEN-RECU" -> save ./out/s
$ VXS_UNDO=0 vxs s.vxs; echo rc=$?; cat hors.txt
rc=0
PAR-UN-LIEN-RECU
```
`mkdir` à travers un lien cassé échoue (« File exists ») : il n'est pas
touché. Gravité Haute maintenue.

**confinement-02 — `cp` à travers un lien cassé : reproduit.**
```
écriture hors de `write ./out` par cp : /tmp/.tmpFuWdAO/hors.txt a été créé
```
Le test prouve son titre. La cause est la même que pour le n°01. Pour la
synthèse : une seule correction, dans `resolve` ou par `O_NOFOLLOW`, couvre
les deux. Ce sont deux tests pour une même cause.

### Rôle 3 — secrets, traces, chaîne d'approvisionnement

**secrets-01 — secret avec `"` ou `\` en clair dans le journal : reproduit.**
```
secret en clair (échappé JSON) dans le journal : {…,"action":"exec","args":["echo","Mot\"De\\Passe-42"],…}
```
Le test vérifie d'abord que l'action est journalisée, puis que le secret
n'apparaît ni dans la ligne brute ni dans le JSON décodé : il prouve bien son
titre.

**secrets-02 — apostrophe en `--dry-run` : reproduit.**
```
secret en clair en --dry-run : [DRY] echo 'l'\''arbre-SECRET-42'
```

**secrets-03 — `save` écrit en clair un secret capté dans une sortie : reproduit.**
```
secret en clair dans trace.txt : connexion avec motdepasse42
```
Le test vérifie aussi que l'écran est masqué (`connexion avec ******`) :
l'écart entre l'écran et le fichier est bien prouvé. *Remarque de gravité* :
un script malveillant peut de toute façon écrire le secret avec `reveal`
(secrets-04). La faille protège donc surtout un script honnête contre une
fuite involontaire, par exemple une trace `curl -v`. Cela reste « secret en
clair dans un fichier », classé Haute par la grille : je ne change pas la
gravité.

**secrets-04 — `reveal` puis `upper` : reproduit.**
```
secret en clair après upper : MOTDEPASSE42
```
Faible : d'accord. On peut aussi considérer que c'est une erreur de
documentation (`help reveal`).

**secrets-05 — journal rendu illisible par un secret `","` : reproduit.**
```
ligne illisible (expected `,` or `}` at line 1 column 51) : {"ts":…,"id":"12682-1******phase":"start******script":"s.vxs******action":"rm******…
```
Le test vérifie que `rm` a bien eu lieu et qu'il est absent du journal
lisible. Il prouve son titre. Même cause que secrets-01, dans
`audit.rs` : le masquage est fait après la sérialisation.

**secrets-06 — `undo` écrase un fichier modifié depuis `save --force` : reproduit.**
```
assertion `left == right` failed: undo a écrasé un fichier modifié depuis
  left: "version 1"
 right: "travail important fait après le script"
```

**secrets-07 — `undo` supprime un dossier modifié à taille égale : reproduit.**
```
  left: None
 right: Some("BBBB")
```

**secrets-08 — `undo` tronque un fichier réécrit depuis `--append` : reproduit.**
```
  left: "NOUVEA"
 right: "NOUVEAU-TXT"
```
Pour 06, 07 et 08, les tests redirigent `HOME`, `XDG_STATE_HOME`,
`VXS_TRASH_DIR` et le journal vers le dossier temporaire : rien ne touche le
vrai dossier personnel.

**secrets-09 — `undo` restaure à travers un lien posé par un script confiné : reproduit.**
```
undo a écrit hors de `write ./out`, à travers un lien posé par le script
```
Le test vérifie que le script lui-même réussit, puis que
`victime/authorized_keys` apparaît après `vxs undo`. Il prouve son titre.
*Remarque* : l'exploitation suppose que l'utilisateur lance `vxs undo` après
le script. C'est un geste normal, proposé par VXS lui-même, et pas une
action improbable. Haute maintenue.

**secrets-10 — `vxs install` suit un lien `vxs_modules` : reproduit.**
```
vxs install a effacé un dossier hors du projet
```
`git` était présent, donc le test n'a pas été sauté. Le dépôt est local, sans
réseau. Le scénario (un dépôt cloné qui contient un lien `vxs_modules`) est
réaliste, puisque git conserve les liens. Haute : d'accord.

**secrets-11 — `--require-trust` contourné par l'entrée standard : reproduit.**
```
script non validé exécuté malgré --require-trust : VXS 1.0.0-beta.2 — … EXECUTE-SANS-VALIDATION
```
D'accord avec la baisse à Moyenne : l'attaquant D ne choisit pas la façon
dont le script est lancé.

## Remarques pour la synthèse (phase 3)

- **Causes communes** : confinement-01 et 02 (lien cassé, `resolve`) ;
  secrets-01 et 05 (masquage après sérialisation dans `audit.rs`) ; secrets-06,
  07 et 08 (empreintes incomplètes dans `trash.rs`). Il faut les compter comme
  failles distinctes, puisque chaque test est distinct, mais les corriger
  ensemble.
- **Lien avec mon rapport** : mon E-06 (SQLite WAL) est aussi une écriture
  hors de `write` par le processus VXS lui-même, qui n'est pas confiné par
  Landlock, comme confinement-01 et 02. Confiner le processus VXS (au moins
  en écriture) fermerait probablement les trois à la fois (non vérifié).
- **Aucun désaccord** de reproduction. Aucun test ne réussit sur le commit
  vérifié.
