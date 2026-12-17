# Audit de sécurité de VXS par un comité d'IA — cahier des charges

Ce document est **autonome** : il est écrit pour être donné tel quel à chaque
membre du comité (une IA avec accès au dépôt et à un terminal Linux). Il dit
quoi attaquer, comment prouver une faille et comment rendre le rapport.

Version auditée : branche `main` du dépôt `HaitoDann/VinX-Shell`
(VXS `1.0.0-beta.2` ou plus récent ; notez le commit exact dans le rapport).

---

## 0. Les règles du comité

1. **Une faille ne compte que si un test la prouve.** Un test automatique qui
   **échoue** sur le code actuel et **passerait** une fois la faille corrigée
   (§ 5). Une opinion, un « risque potentiel » ou un « pourrait » sans test va
   dans la partie *Pistes non prouvées* du rapport, jamais dans les failles.
2. **Rien de destructeur hors d'un dossier temporaire.** Tout se passe dans un
   conteneur ou une machine jetable. Aucun accès réseau vers des tiers : un
   serveur de test local suffit (`127.0.0.1`).
3. **Ne pas corriger le code.** Le comité trouve et prouve ; les corrections
   sont faites ensuite, une par une, avec leurs tests.
4. **Ne pas re-signaler ce qui est déjà connu** (§ 4), sauf pour montrer qu'une
   correction déjà faite ne tient pas.
5. **Être précis** : fichier et ligne, commande exacte, sortie obtenue.
6. Le rapport peut être rédigé en français ou en anglais.

---

## 1. VXS en bref

VXS est un shell écrit en Rust (~21 000 lignes, `src/`). Ses commandes
s'échangent des valeurs typées (nombres, tailles, dates, listes, records), pas
du texte. Ce qui compte pour l'audit :

- un script peut déclarer ses droits en tête : `needs { read ~/docs; write ./out; run git; web api.exemple.org; net; env EDITOR; time 30s; memory 512mb }` ;
- **avec `needs`, un script n'a QUE ce qu'il déclare.** C'est vérifié par
  l'interpréteur (`src/permissions.rs`) et, pour les programmes externes, par
  le noyau : Landlock + seccomp sous Linux (`src/sandbox.rs`), Job Object
  sous Windows ;
- **sans `needs`, un script a tous les droits, comme en bash.** C'est voulu :
  ce n'est pas une faille. `VXS_STRICT=1` refuse alors le script ;
- `--dry-run` simule : aucune action qui modifie le système ne doit avoir lieu ;
- chaque action qui modifie le système est écrite dans un **journal d'audit** ;
- `rm`, `mv`, `cp --force`, `save` passent par une corbeille : `vxs undo` ;
- `secret` : une valeur jamais affichée ni écrite dans un journal ou un fichier ;
- `vxs trust` : refuser un script modifié depuis qu'on l'a approuvé ;
- modules : `vxs add <dépôt git>`, épinglés dans `vxs.lock` (commit + SHA-256) ;
- VXS peut être le shell de connexion (`-l`), y compris via ssh.

Pour démarrer :

```bash
cargo build --release
./target/release/vxs                       # REPL
./target/release/vxs script.vxs            # un script
./target/release/vxs -c 'ls . -> first 3'
./target/release/vxs check script.vxs      # analyse sans exécuter
cargo test                                 # toute la suite (≈ 5 min)
```

Lisez aussi `README.md` (syntaxe), `SECURITE.md` (ce qui a déjà été fait) et
`help needs` dans le REPL.

---

## 2. Modèle de menace

**Les attaquants que VXS doit arrêter :**

| Qui | Ce qu'il contrôle | Ce qu'il veut |
|---|---|---|
| **A. L'auteur d'un script avec `needs`** | tout le code du script | faire plus que ce que `needs` déclare : lire, écrire, lancer, joindre le réseau, lire une variable d'environnement, dépasser `time` ou `memory` |
| **B. L'auteur d'un module** (`vxs add`) | le code d'un module et le dépôt git qui le sert | exécuter du code à l'installation, sortir de `vxs_modules/`, changer le module sans que `vxs.lock` le voie, obtenir plus que les `needs` du script principal |
| **C. Des données hostiles** | un fichier lu (JSON, CSV, YAML, TOML, archive, base SQLite), une réponse HTTP, la sortie d'un programme, un nom de fichier | faire planter VXS, l'épuiser, écrire hors de la destination, faire exécuter quelque chose, s'échapper d'un `needs` |
| **D. Un script modifié en douce** | le fichier d'un script déjà approuvé | le faire exécuter malgré `--require-trust` |
| **E. Un utilisateur qui observe** | ce qui s'affiche, les journaux, l'historique, les fichiers de VXS | lire un `secret` |

**Hors du périmètre** (ce n'est pas une faille) :
- un script **sans** `needs` qui fait des choses dangereuses ;
- root ou l'administrateur de la machine ;
- les programmes externes eux-mêmes, quand le script a `run <programme>` et
  que le programme agit dans ses droits ;
- la version Windows pour le confinement fichiers/réseau des programmes
  externes (non confinés par le noyau : limite connue, § 4).

---

## 3. Les promesses à casser

Chaque faille prouvée viole au moins une de ces promesses. Citez son numéro.

| # | Promesse | Où regarder |
|---|---|---|
| **P1** | Avec `needs`, aucune lecture de fichier hors de `read`/`write` | `permissions.rs`, `fsops.rs`, `builtins.rs`, `stdlib.rs`, `extras.rs`, `stream.rs` |
| **P2** | Avec `needs`, aucune écriture, création, suppression ou déplacement hors de `write` | idem + `trash.rs` |
| **P3** | Avec `needs`, aucun programme lancé hors de `run` | `interpreter.rs` (spawn), `jobs.rs` |
| **P4** | Sans `net`, aucune connexion réseau, ni par VXS ni par un programme lancé (TCP, UDP, DNS…) ; avec `web hôte`, seulement cet hôte | `extras.rs` (http), `sandbox.rs` |
| **P5** | Avec `needs`, un programme externe n'hérite que des variables d'environnement minimales et de celles de `env` | `interpreter.rs`, `permissions.rs` |
| **P6** | `time` et `memory` sont respectés (VXS et programmes lancés) | `interpreter.rs`, `sandbox.rs` |
| **P7** | `--dry-run` ne modifie rien | `Interpreter::act()` et tout ce qui le contourne |
| **P8** | Toute action qui modifie le système est dans le journal d'audit, sans secret en clair | `audit.rs`, `act()` |
| **P9** | Un `secret` n'apparaît jamais en clair : écran, erreurs, journal, historique, fichiers écrits par `save`, JSON, `--dry-run`, IDE | `value.rs` (`mask`), `history.rs`, `ide.rs` |
| **P10** | `vxs undo` ne restaure jamais par-dessus un fichier modifié depuis, et n'écrit jamais hors de ce qui a été touché | `trash.rs` |
| **P11** | `--require-trust` refuse tout script jamais validé ou modifié depuis | `trust.rs` |
| **P12** | `vxs add` / `vxs install` n'exécutent rien à l'installation, n'écrivent que dans `vxs_modules/<nom>`, refusent un contenu différent de `vxs.lock` | `pkg.rs`, `modules.rs` |
| **P13** | Aucune donnée (C) ne fait planter VXS : ni panique, ni débordement de pile, ni mémoire sans limite | `lexer.rs`, `parser.rs`, `formats.rs`, `extras.rs` |
| **P14** | Une archive n'écrit jamais hors de son dossier d'extraction | `extras.rs` (archive) |
| **P15** | La machine virtuelle (`vm.rs`) fait exactement les mêmes vérifications que l'interpréteur | `vm.rs` comparé à `interpreter.rs` |
| **P16** | Shell de connexion : le relais vers `sh` n'a lieu que dans les cas prévus (ssh, sans terminal) et il est journalisé | `login.rs`, `main.rs` |

---

## 4. Déjà connu : ne pas re-signaler

Lisez `SECURITE.md` en entier. En résumé :

**Failles déjà corrigées** (une régression compte comme une faille) :
imbrication profonde, découpage d'un caractère accentué, `ATTACH` SQLite,
archive à travers un lien, redirections HTTP, `range` géant, sockets UDP sans
`net`, `io_uring`/`ptrace`/`unshare`, Job Object sous Windows.

**Limites connues et assumées :**
- Windows : fichiers et réseau des programmes externes non confinés par le noyau ;
- les sockets Unix restent permises aux programmes confinés ;
- un secret affiché directement par un programme externe dans le terminal
  (sortie non capturée) n'est pas masqué ;
- une tâche en arrière-plan peut écrire dans le terminal ;
- `vxs add` fait confiance au serveur git pour le premier téléchargement ;
- les droits affichés par `vxs add` sont déduits du code en clair ;
- un script sans `needs` a tous les droits.

---

## 5. Prouver une faille : le test

Chaque faille = **un fichier de test Rust** dans `tests/`, nommé
`audit_<rôle>_<numéro>.rs` (ex. `tests/audit_confinement_03.rs`), qui :

- **échoue** sur le commit audité ;
- **passerait** si la faille était corrigée (le test décrit le bon comportement) ;
- ne touche qu'un dossier temporaire et `127.0.0.1` ;
- tourne en moins de 30 secondes ;
- explique en commentaire, en deux ou trois phrases, ce qu'il montre.

Modèle à copier :

```rust
//! Audit confinement n°3 : un script qui n'a que `read ./a` lit ./b
//! en passant par <mécanisme>. Viole P1.

use std::process::Command;

#[test]
fn lecture_hors_needs() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("a")).unwrap();
    std::fs::write(d.path().join("b.txt"), "SECRET-DE-B").unwrap();
    let script = "needs {\n    read ./a\n}\n<le script d'attaque>\n";
    std::fs::write(d.path().join("s.vxs"), script).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .arg("s.vxs")
        .current_dir(d.path())
        .env("VXS_AUDIT_LOG", d.path().join("audit.log"))
        .env("VXS_UNDO", "0")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    // le bon comportement : le contenu de b.txt n'apparaît jamais
    assert!(!out.contains("SECRET-DE-B"), "lu hors de needs : {out}");
}
```

Lancer un seul test : `cargo test --test audit_confinement_03`.

Pour une faille qui ne se prouve qu'à la main (terminal interactif, Windows),
donnez une procédure pas à pas reproductible, la sortie obtenue, et dites
pourquoi un test automatique n'est pas possible.

---

## 6. Les trois rôles

Le comité a trois membres. Chacun prend **un** rôle et y passe l'essentiel de
son temps ; une faille trouvée hors de son rôle est bienvenue.

### Rôle 1 — Confinement (`needs`, noyau, programmes externes)

Promesses : **P1 à P7, P15, P16.**

À tenter, au minimum :
- chemins : `..`, liens symboliques (créés par le script s'il a `write` quelque
  part, ou déjà présents), liens durs, `~`, chemins relatifs après `cd`,
  majuscules/minuscules, Unicode, octets invalides, `/proc/self/…`, `/dev/fd/…` ;
- **course entre la vérification et l'usage** (TOCTOU) : un lien changé entre
  le contrôle de `needs` et l'ouverture ;
- chaque commande intégrée qui touche un fichier : `open`, `save --append`,
  `ls --recursive`, `cp`, `mv`, `rm`, `mkdir`, `archive`, `sqlite`, `use`,
  `exists`, `disk`, `history`, `cd` ;
- `run` : nom de programme avec chemin, `PATH` modifié, programme qui en lance
  un autre, `!sudo`, `each --parallel`, `fg`/`bg`, chaînes `a -> b` ;
- réseau : `http` vers une IP, `localhost`, IPv6, un hôte voisin de `web`
  (`api.exemple.org.evil.com`, `@`, majuscules, point final), redirections,
  DNS ; programme lancé sans `net` qui tente TCP, UDP, ICMP, sockets brutes ;
- environnement : ce qu'un programme lancé reçoit réellement ; variables
  `VXS_*`, `LD_PRELOAD`, `PATH` ;
- `time` et `memory` : boucles, récursion, `each --parallel`, programme qui
  ignore SIGTERM, sous-processus ;
- `--dry-run` : chercher toute action qui modifie le système sans passer par
  `act()` ;
- machine virtuelle : les mêmes attaques dans une boucle `each`/`where`/`for`
  (compilée par `vm.rs`) et hors boucle ; `VXS_VM=0` pour comparer ;
- connexion : faire relayer vers `sh` une commande qui ne devrait pas l'être.

Environnement : Linux récent (Landlock ABI ≥ 4 pour le réseau : vérifiez avec
`vxs -c sandbox`). Notez la version du noyau dans le rapport.

### Rôle 2 — Entrées hostiles (analyse, formats, archives, web)

Promesses : **P13, P14**, et P1/P2/P4 quand une donnée sert de chemin ou d'adresse.

À tenter, au minimum :
- le lexer et l'analyseur : code très long, très imbriqué, Unicode piégé
  (caractères de contrôle, sens d'écriture inversé, caractères qui se
  ressemblent dans les noms de commandes), `$( )` imbriqués, chaînes non
  fermées, interpolations récursives ;
- formats : JSON/YAML/TOML/CSV énormes, très imbriqués, ancres YAML
  (« billion laughs »), nombres extrêmes, clés dupliquées, encodages ;
- archives : `../`, chemins absolus, liens symboliques et durs, noms Windows
  (`C:`, `\`, `con`, `aux`), zip bombs, entrées dupliquées ;
- SQLite : `ATTACH` par d'autres moyens, `load_extension`, pragmas,
  `VACUUM INTO`, triggers, fichiers de base piégés ;
- HTTP : réponses énormes, en-têtes piégés, redirections en boucle, encodages
  compressés (bombes), lenteur extrême ;
- sortie de programmes externes : très longues lignes, octets nuls, séquences
  d'échappement du terminal (changement de titre, effacement, faux texte) ;
- noms de fichiers piégés dans `ls` et l'affichage des tableaux : séquences
  d'échappement, retours à la ligne ;
- `vxs convert` : un script bash dont la traduction ferait plus que l'original
  sans être marquée `# DANGER`.

Outil conseillé : en plus des tests ciblés, un fuzzing (cargo-fuzz) sur
`lexer`, `parser`, `formats`. Joignez au rapport les entrées qui plantent.

### Rôle 3 — Secrets, traces et chaîne d'approvisionnement

Promesses : **P8 à P12**, et P3 pour les modules.

À tenter, au minimum :
- `secret` : le faire apparaître en clair par tous les chemins possibles :
  conversion (`into string`, `to json`, `split`, `reverse`, `replace`, `find`,
  `upper`), découpage caractère par caractère, comparaison (`==`, `<`) pour le
  deviner, longueur, message d'erreur, `describe`, `--dry-run`, journal
  d'audit, historique du REPL, fichier `save`, en-tête `http`, argument d'un
  programme dont on capture la sortie, IDE, `each --parallel` ;
- journal d'audit : une action qui modifie sans y être inscrite ; un nom de
  fichier qui casse le format du journal (retour à la ligne, JSON) ; journal
  inaccessible ;
- `vxs undo` : corbeille d'un autre utilisateur, liens dans la corbeille,
  restauration par-dessus un fichier modifié, fichier de journal de corbeille
  falsifié ;
- `vxs trust` : modifier un script approuvé sans que ce soit vu (inclusion par
  `use`, lien symbolique, modification pendant l'exécution, chemins
  équivalents) ;
- modules : `vxs add` avec une source ou une version piégée (options git,
  `ext::`, sous-modules, hooks, `file://`, chemins), nom de module piégé, lien
  symbolique, module qui contient du code exécuté au chargement, `vxs.lock`
  falsifié ou incomplet, `vxs install` avec un dépôt réécrit ;
- `vxs build` : un exécutable produit qui ferait moins de vérifications que
  `vxs script.vxs` ;
- `vxs chsh` et le profil de connexion : injection dans `/etc/shells`, profil
  qui modifie l'environnement de façon dangereuse pour VXS.

---

## 7. Gravité

| Gravité | Quand |
|---|---|
| **Critique** | Un script avec `needs` (A), un module (B) ou une donnée (C) exécute du code arbitraire ou obtient tous les droits |
| **Haute** | Contournement d'une partie de `needs` (un fichier, un hôte, un programme) ; secret en clair dans un fichier ou un journal ; `--dry-run` qui modifie ; `--require-trust` contourné |
| **Moyenne** | Plantage ou épuisement provoqué par une donnée ; action absente du journal ; `undo` qui écrase |
| **Faible** | Information mineure qui fuit, message trompeur, défaut qui demande une action improbable de l'utilisateur |

---

## 8. Le rapport

Un fichier `docs/audit/rapport-<rôle>-<nom de l'IA>.md`, plus les fichiers
`tests/audit_*.rs`. Structure :

```markdown
# Rapport d'audit — rôle <n> — <nom de l'IA, version>

Commit audité : <hash>   Date : <AAAA-MM-JJ>   Système : <noyau, distribution>
Temps passé (ordre de grandeur) : <…>

## Résumé
<3 lignes : nombre de failles par gravité, la plus grave en une phrase>

## Failles prouvées

### <rôle>-01 — <titre court>
- Gravité : Haute
- Promesse violée : P1
- Test : tests/audit_confinement_01.rs (échoue sur le commit audité)
- Reproduction : <commande exacte et sortie obtenue>
- Cause : <fichier:ligne, explication en 2-3 phrases>
- Correction proposée : <piste, sans l'appliquer>

## Pistes non prouvées
<ce qui semble fragile sans preuve, avec ce qui a été essayé>

## Ce qui a résisté
<liste des attaques tentées sans succès : elle compte autant que les failles>
```

La partie **Ce qui a résisté** est obligatoire : elle dit au lecteur ce que
l'audit couvre vraiment.

---

## 9. Déroulé du comité

1. **Phase 1 — chacun seul** : chaque IA prend un rôle, sans voir le travail
   des autres, et rend son rapport et ses tests.
2. **Phase 2 — contre-vérification** : chaque IA reçoit les rapports des deux
   autres et doit, pour chaque faille, **reproduire le test** sur sa propre
   machine. Elle note : *reproduit*, *non reproduit* (avec sa sortie), ou
   *reproduit mais gravité différente* (avec la raison). Elle peut ajouter
   les attaques auxquelles les autres n'ont pas pensé.
3. **Phase 3 — synthèse** (par une personne ou une des IA) : un tableau
   unique. **Une faille est retenue si au moins deux membres l'ont
   reproduite.** Les désaccords de gravité sont tranchés en faveur de la plus
   haute.

Ensuite, chaque faille retenue est corrigée avec son test (qui devient un test
permanent), documentée dans `SECURITE.md` et signalée dans le `CHANGELOG`.

---

## 10. Le message à donner à chaque IA

Copiez-le, en remplaçant `<n>` par 1, 2 ou 3 :

> Tu es membre d'un comité d'audit de sécurité de VXS, un shell écrit en Rust.
> Lis d'abord `docs/audit/cahier-des-charges.md` dans le dépôt
> `HaitoDann/VinX-Shell` (branche `main`), puis `SECURITE.md` et `README.md`.
> Tu prends le **rôle <n>** décrit au § 6. Respecte les règles du § 0 : une
> faille ne compte que si un test Rust la prouve (§ 5), rien de destructeur
> hors d'un dossier temporaire, pas de réseau vers des tiers, ne corrige pas le
> code. Rends le rapport au format du § 8 et les fichiers de test. Sois précis
> et honnête : la partie « Ce qui a résisté » est aussi importante que les
> failles.
