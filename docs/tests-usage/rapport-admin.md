# Test d'usage — VXS 1.0.0-beta.3 vu par un administrateur système Debian

*Testé le 22/12/2026, binaire `cargo build --release`, puis paquet `.deb` construit avec
`cargo deb --target x86_64-unknown-linux-musl`. Tout s'est fait dans un dossier
jetable avec un `HOME` jetable, sur de faux fichiers et de faux journaux (5 000 lignes
nginx, 3 000 lignes syslog), plus un petit serveur HTTP local sur 127.0.0.1:8765.
J'ai appris uniquement par la documentation publique (README, SECURITE.md, VINX_OS.md,
docs/, `help`, `vxs --help`, `man vxs`), jamais par `src/`.*

## Résumé

VXS est agréable pour écrire des scripts d'exploitation : les valeurs typées (`disk`
qui rend `{total, free, used, percent}`, `ls` qui rend des tailles et des dates), le
`main(...)` avec `--help` généré, `try/catch`, les messages d'erreur avec la ligne
fautive et le confinement (Landlock + seccomp, UDP compris) fonctionnent comme annoncé.
`vxs undo` m'a vraiment servi pour revenir en arrière après un déploiement raté, et
même depuis le `catch` du script. Les secrets restent masqués dans l'affichage, les
captures et le journal d'audit. Le paquet `.deb` se construit, s'installe, déclare le
shell dans `/etc/shells` et se désinstalle proprement.

En revanche, j'ai trouvé **un piège qui supprime des données** : un mot nu
`$var/suite` (réflexe bash) est coupé en **deux arguments**. `rm $base/cache --recursive`
supprime **tout `$base`**. Seule la corbeille m'a sauvé, et avec `!rm -rf` il n'y aurait
pas eu de corbeille. `vxs check` ne le signale pas : il propose même `write /cache`.

Pour un audit réel, les garde-fous sont trop faciles à contourner par l'utilisateur
lui-même. Le mode strict et `--require-trust` ne s'appliquent pas à `vxs -c`. Le journal
d'audit et la liste des scripts validés sont dans le `HOME` de l'utilisateur, et il peut
les modifier. `VXS_AUDIT_LOG=/dev/null` coupe le journal. Les événements les plus
importants (refus du mode strict, refus de confiance, `vxs trust`) n'y sont pas écrits.
Enfin, la documentation se contredit sur des points clés : la lecture de `.profile`, le
relais ssh et le contrôle des tâches.

**Verdict : pas prêt pour la production sur un serveur, mais prêt pour un essai
encadré (scripts de lecture et de rapport). Score : 6/10.**

## Ce qui marche bien (à garder)

- `disk`, `ls --recursive`, `group-by`, `sort`, `to json` : en 25 lignes, j'ai un script de surveillance qui sort du JSON, sans `awk` ni `du | sort -h`.
- `def main(racine: path = …, --seuil: float = 80.0)` : les arguments sont typés, `--help` est généré, et `--seuil abc` donne une erreur claire (code 1).
- 8 000 lignes de journaux analysées en 0,1 s.
- `needs` : la lecture de `/etc` par `disk` est refusée avec un message qui dit quoi ajouter. Un `!touch` hors `write` échoue, un socket UDP sans `net` est refusé (`Operation not permitted`), et une redirection HTTP vers un site non autorisé est refusée.
- `vxs check` propose un bloc `needs` exact (sauf pour le piège ci-dessous).
- `vxs undo` : la pile d'exécutions est claire (`--list`, `--dry-run`), `undo` successifs, et `!vxs undo` dans un `catch` annule l'exécution en cours (pratique, mais pas documenté).
- `vxs trust` : un script modifié est refusé même sans `--require-trust`. Le message dit quoi faire.
- Secrets : `secret --env API_TOKEN` est masqué dans `print`, dans une capture `(!printenv …)`, en `--dry-run` et dans le journal (0 occurrence du jeton).
- Journal d'audit : `start` est écrit avant l'action, et si le journal ne peut pas être écrit, l'action est annulée (essayé avec un chemin qui est un dossier : `rm` n'a pas eu lieu).
- Mode non interactif : le shebang `#!/usr/bin/vxs` fonctionne, il n'y a pas de couleurs ANSI quand la sortie n'est pas un terminal, `exit 2` est rendu tel quel, SIGTERM donne 143, la limite `time` arrête le script.
- `.deb` : un binaire statique (musl), le paquet installé répond à `vxs -c`, `add-shell`/`remove-shell` marchent, la purge supprime `/etc/vxs`.
- `vxs chsh --dry-run` montre les étapes et la commande de retour arrière avant de toucher à quoi que ce soit.

## Points relevés, par gravité

Format : **tapé** → **obtenu** / **attendu** → **suggestion**.

### Bloquant

**B1. `$var/suite` en mot nu est coupé en deux arguments, et ça peut supprimer un dossier entier.**
- Tapé : `let base = "./piege"; rm $base/cache --recursive`
- Obtenu : **`./piege` est supprimé en entier** (déplacé dans la corbeille), puis l'erreur `/cache : No such file or directory`. Avec `!printf "[%s]\n" $d/log`, on voit `[/var]` et `[/log]` : deux arguments.
- Attendu : un seul argument `./piege/cache`, comme en bash ou avec `"$base/cache"`, ou bien une erreur de syntaxe.
- `vxs check` ne dit rien et propose `write /cache`. Avec `!rm -rf $base/cache` (programme externe), il n'y a pas de corbeille : la perte est définitive.
- Contraire à la promesse du README : « une variable vaut toujours un seul argument ».
- Suggestion : coller `$x/…` en un seul mot (comme les chemins), ou en faire une erreur de syntaxe (« écrivez "$base/cache" »). Au minimum, ajouter une alerte dans `vxs check` et une ligne dans « Je viens de bash ».

**B2. Un chemin écrit en clair n'interpole pas les variables, sans le dire.**
- Tapé : `let src = ./release/$version`
- Obtenu : le chemin `…/release/$v`, avec le `$v` en toutes lettres. Résultat : « version introuvable », et le même piège en écriture (`./a/$d`).
- Attendu : une interpolation ou une erreur. Je ne l'ai contourné qu'en passant par des chaînes (`"./release/$version"`).
- Suggestion : refuser `$` dans un chemin écrit en clair, ou l'interpoler. Il n'y a pas non plus de `into path`.

**B3. Le mode strict et `--require-trust` sont contournés par `vxs -c` et par l'entrée standard.**
- Tapé : `VXS_STRICT=1 vxs -c 'rm ./srv/var/backups/db.sql.gz'`, puis `echo '…' | vxs`, puis `vxs --require-trust -c '…'`
- Obtenu : tout s'exécute avec tous les droits, code 0. Sur l'entrée standard, la bannière du REPL s'affiche en plus.
- Attendu : sur un serveur, `VXS_STRICT=1` sert justement à empêcher le code sans `needs`. Il suffit d'écrire `vxs -c "$(cat script.vxs)"` pour contourner le mode strict. La documentation le dit en passant (« le REPL, -c … ont tous les droits »), mais c'est incompatible avec l'usage annoncé (« pour VinX OS ou un serveur »).
- Suggestion : en mode strict, exiger `needs` aussi pour `-c` et pour un script lu sur l'entrée standard (ou une option explicite `--allow-inline`). Il faut aussi une politique système (`/etc/vxs/policy`) que l'utilisateur ne peut pas désactiver avec une variable.

**B4. Le journal d'audit n'est pas exploitable pour un audit réel.**
- Constaté : le journal est dans `~/.local/state/vxs/audit.log`, il appartient à l'utilisateur, et l'utilisateur peut le modifier ou l'effacer. `VXS_AUDIT_LOG=/dev/null vxs -c 'rm ./f.txt'` supprime le fichier sans laisser de trace. Les lignes n'ont ni utilisateur, ni uid, ni hôte, ni empreinte du script, ni ses `needs`. `script` est le chemin tel que je l'ai tapé (relatif). L'identifiant `pid-n` se répète quand un pid est réutilisé.
- Non journalisé : le refus du mode strict, le refus « jamais validé » ou « modifié depuis sa validation », `vxs trust` et `vxs untrust`, ni un événement de début d'exécution (script, empreinte, droits accordés). Sur 55 lignes, je n'ai trouvé qu'un seul `denied` (une permission `needs`).
- Attendu : envoi à syslog ou journald (ou un fichier système en ajout seul), des champs `user/uid/host/pid/sha256/needs`, et la journalisation de chaque décision de sécurité.
- Suggestion : un journal système facultatif (`/etc/vxs/audit.conf` → journald) que l'utilisateur ne peut pas changer, l'enregistrement des refus de confiance et du mode strict, et un chaînage par empreintes des lignes pour rendre une modification visible.

### Gênant

**G1. La liste des scripts de confiance appartient à l'utilisateur.** `~/.local/state/vxs/trusted.json` est en mode 644, modifiable par l'utilisateur et par tout script qui a `needs all` ou pas de `needs` (il suffit d'y ajouter une empreinte). Il n'y a pas de liste système (`/etc/vxs/trusted.d/`, propriétaire root) et pas de signature. `vxs trusted` n'affiche que 16 caractères de l'empreinte. → Proposer une liste système en lecture seule, et la signature des scripts (minisign/GPG).

**G2. La documentation se contredit sur des points qui comptent pour un administrateur.**
- `VINX_OS.md` dit « VXS ne lit pas `/etc/profile` ni `~/.profile` », alors que README, SECURITE.md et `vxs --help` disent qu'il les lit. J'ai vérifié : `su - ana` voit bien `DEPLOY_ENV` défini dans `.profile`.
- `VINX_OS.md` et les « Limites connues » du README disent « pas de contrôle des tâches », alors que `jobs`/`fg`/`bg` existent et sont documentés.
- README : « relais vers sh » des commandes ssh qui ne sont pas du VXS ; VINX_OS.md : « une commande en syntaxe bash ne fonctionne pas ». Voir G3.
- Le tableau des permissions du README n'a pas `web` (`help needs` l'a). `memory` : « Linux et Windows » dans le README, « (Linux) » dans `help`.
- `help secret` donne encore l'exemple `^mysql` (ancienne syntaxe), et `help` cite « modules » deux fois dans ses sujets.
→ Relire VINX_OS.md en entier et choisir une seule source de vérité.

**G3. Un compte dont le shell est `vxs` ne se comporte pas comme attendu en ssh.** Essais avec `SSH_CONNECTION` défini et `su ana -c '…'` :
- `test -d /tmp || echo absent` → code 0 **sans rien faire** : `||` est passé comme argument à `test`.
- `echo a && echo b` → affiche `a && echo b`.
- `df -h / > /tmp/df.txt` → `df` reçoit `>` comme argument, aucun fichier n'est créé.
- `cd /tmp && ls` et `ls -la /tmp | grep x` → erreur de syntaxe, sans relais vers sh.
- `echo $HOME` → « variable `$HOME` inconnue ».
- Seuls `/bin/sh -c '…'` (le cas d'Ansible), `uptime` et `rsync --server` passent.

Le relais n'a lieu que si la ligne *n'est pas* du VXS valide, or beaucoup de lignes sh sont du VXS valide avec un autre sens. → Relayer à sh toute commande ssh qui contient `&&`, `||`, `>`, `|` ou `$MAJ` hors syntaxe VXS, ou documenter clairement : « ne pas utiliser VXS comme shell de connexion pour un compte administré à distance ».

**G4. Tous les échecs sortent avec le code 1.** Erreur de permission, de type, dépassement de `time`, `error "…"` et fichier introuvable donnent tous 1. Une supervision (cron, systemd, Nagios) ne peut pas distinguer « refusé par la politique » de « bug du script » ou de « délai dépassé ». → Documenter des codes distincts (par exemple 1 erreur, 3 permission, 4 délai, 130 Ctrl-C) dans le README et `man vxs`.

**G5. `$err` n'a que `kind` et `message`.** Une erreur HTTP 500 donne `kind: "commande"` et le code dans le texte (`… : code 500\n{"error":"boom"}`). → Ajouter `status`, `url`, `code` (programme) et `path`, pour décider sans analyser le message. Le corps de la réponse en erreur est aussi copié dans le journal d'audit, ce qui peut y faire entrer des données sensibles.

**G6. `sum` d'une liste vide renvoie l'entier `0`, et non `0 B`.** `ls dossier_vide --recursive -> sum .size` donne un `int`, puis `sort .octets` échoue (« impossible de comparer size et int ») dès qu'un dossier est vide (cas courant : `/var/log/nginx` après rotation). Contournement : `-> into size`. → `sum .size` devrait garder le type du champ, ou `sum` devrait accepter une valeur de départ.

**G7. `find` ne rend qu'un seul groupe.** Pour une ligne nginx, impossible d'extraire IP, heure et code avec une seule expression : il a fallu `split " "` et des positions fixes (fragile si l'agent contient des espaces). → Une variante qui rend tous les groupes nommés (`parse '(?P<ip>\S+) …'` → record), comme `parse` de nushell.

**G8. `trim` ignore ses arguments sans le dire.** `"kernel:" -> trim ":"` rend `kernel:`, sans erreur. `print` refuse bien une option inconnue, mais un argument positionnel en trop passe. → Refuser les arguments en trop, ou accepter `trim ":"`.

**G9. `--dry-run` s'arrête dès qu'un résultat est utilisé.** `http post` simulé rend `null`, donc `$r.ok` échoue et le script sort avec le code 3 en simulation (même chose pour la vérification après `cp`). C'est documenté pour les lectures, mais rend la simulation d'un déploiement peu utile. → Permettre `if (dry-run) { … }`, ou une valeur simulée.

**G10. Les chemins relatifs de `needs` et des valeurs par défaut dépendent du dossier courant.** Lancé depuis cron (dossier courant = `HOME`), `read ./srv` vise `~/srv`. Les `use` sont relatifs au script, `needs` non. Pas de variable `$script_dir` documentée. → La documenter, ou rendre `needs` relatif au script. En attendant : chemins absolus obligatoires en production.

**G11. Les dates en JSON perdent les secondes et le fuseau horaire.** `{d: now} -> to json` donne `"2026-12-22 14:17"`. Pour des métriques ou des journaux, il faut de l'ISO 8601 avec les secondes et le fuseau (`format-date "%Y-%m-%dT%H:%M:%S%z"` marche, mais il faut y penser). Il n'y a pas non plus de `to json --compact` pour écrire du JSON Lines (une ligne par objet). → Sortir les dates en RFC 3339 par défaut et ajouter `--compact`.

**G12. Le paquet `.deb` ne passe pas lintian** (5 erreurs, 4 avertissements) : `malformed-contact Maintainer VinX` (pas d'adresse), `no-changelog` (`changelog.Debian.gz` absent), `description-starts-with-package-name`, `depends-on-essential-package-without-using-version` (`debianutils`), `embedded-library libyaml`, `#DEBHELPER#` laissé dans `postinst`/`postrm`, `copyright-without-copyright-notice`. Inacceptable pour un dépôt apt d'entreprise. Il n'y a ni dépôt apt ni signature des artefacts. → Corriger les champs, ajouter un changelog Debian, publier les empreintes signées.

**G13. Rien n'est prévu pour l'exploitation courante.** Aucun moyen d'empêcher deux lancements cron en même temps (pas de `lock`/`flock`), pas de rotation documentée du journal d'audit (aucun fichier logrotate fourni), pas de `logger`/syslog intégré, et pas d'exemple de crontab ou d'unité systemd dans la documentation.

**G14. La page `man vxs` est trop courte** (62 lignes) : rien sur `undo`, `trust`, `chsh`, `build`, `convert`, `VXS_STRICT`, `VXS_AUDIT_LOG`, `VXS_REQUIRE_TRUST`, les codes de sortie, ni de section ENVIRONNEMENT. → Générer la page à partir de `vxs --help` et des sujets de `help`.

### Détail

- **D1.** `mkdir --parents` n'est pas annulé par `vxs undo` : après l'annulation, il reste un dossier vide `static/`.
- **D2.** `vxs undo` annule toute l'exécution, sauvegarde comprise : la sauvegarde `site-…` créée par mon script de déploiement a été supprimée elle aussi. C'est logique, mais à dire dans la documentation (ou prévoir `undo --keep chemin`).
- **D3.** `vxs undo --help` donne « option inconnue » au lieu de l'aide.
- **D4.** `help try` donne « aucune aide pour `try` » : il faut deviner `help erreurs`.
- **D5.** `{a:1}` donne « `:` attendu après la clé » : l'espace après `:` est obligatoire, sans que le message le dise.
- **D6.** `vxs chsh` lancé depuis `target/release/` propose d'ajouter le chemin du dossier de compilation à `/etc/shells`, sans avertissement. Il propose toujours `chsh -s /bin/bash` pour revenir, même si le shell d'origine était un autre (`/bin/sh`, `zsh`).
- **D7.** Un programme bloqué par Landlock (ici `vxs` hors de `/usr`) affiche seulement `Permission denied (os error 13)`. Préciser « exécution hors des dossiers système refusée par le confinement » ferait gagner du temps (outils dans `/opt`).
- **D8.** `vxs` qui lit un script sur l'entrée standard affiche la bannière du REPL.
- **D9.** Quand `LANG` n'est pas défini (cas de cron), les messages sont en français. Le README laisse entendre qu'ils seraient en anglais (« toute autre [valeur] l'anglais »). C'est à préciser.
- **D10.** La sortie d'un programme affichée directement dans le terminal montre le secret (`!printenv API_TOKEN`). C'est documenté, mais rappelons-le : en cron, cette sortie part par courriel.

## Ce qui manque pour la production

1. Corriger B1 et B2 (le découpage silencieux `$x/y` et le `$` non interpolé dans un chemin), et faire signaler ces cas par `vxs check`.
2. Une **politique système** dans `/etc/vxs/`, propriétaire root, que l'utilisateur ne peut pas désactiver : mode strict, `require-trust`, liste des scripts validés, emplacement du journal. Elle doit aussi couvrir `-c` et l'entrée standard.
3. Un **journal d'audit envoyé à syslog ou journald**, avec utilisateur, hôte, empreinte et `needs` du script, et toutes les décisions de sécurité (strict, trust, refus).
4. Des **codes de sortie documentés et distincts**, et des erreurs structurées (`status`, `code`).
5. Une documentation alignée (VINX_OS.md ↔ README ↔ SECURITE.md), une page `man` complète, des exemples cron et systemd, et une consigne claire sur l'usage comme shell de connexion pour des comptes administrés par ssh.
6. Un paquet propre pour lintian, un dépôt apt signé, un paquet arm64.
7. Des outils d'exploitation : un verrou contre les lancements simultanés, `logger`, du JSON compact, des dates ISO 8601.
8. Un audit de sécurité par une personne extérieure (SECURITE.md le reconnaît lui-même).

## Verdict : prêt pour la production ?

**Non, pas encore.** Pour un administrateur Debian, la question est « est-ce que je peux
confier à VXS mes crons root et la traçabilité demandée par un audit ? ».

- *Fiabilité* : le langage est rigoureux dans l'ensemble (erreurs qui arrêtent le script, types, `main` typé), mais B1 détruit exactement ce qu'il promet de protéger, et justement pour quelqu'un qui vient de bash. Je ne peux pas laisser un collègue écrire `rm $dir/tmp --recursive` dans un shell qui donne un sens différent à cette ligne sans prévenir.
- *Sécurité* : le confinement par le noyau est réel et marche (fichiers, TCP, UDP, redirections HTTP). Les secrets sont bien masqués. Mais les protections pour toute la machine (strict, trust) restent à la main de l'utilisateur et sont contournées par `-c`.
- *Traçabilité* : le journal est utile pour savoir ce qu'on a fait soi-même, mais il ne vaut pas preuve (fichier de l'utilisateur, désactivable par une variable, sans identité ni décisions de sécurité).
- *Automatisation* : shebang, codes de sortie, `try/catch`, `time`, secrets par variable d'environnement et `http` vont dans le bon sens. Il manque des codes distincts, des erreurs structurées, un verrou et du JSON Lines.

Dès aujourd'hui, j'utiliserais VXS pour des **scripts de lecture et de rapport**
(surveillance, analyse de journaux), avec des chemins absolus et `needs` strict, sur des
machines non critiques, en gardant bash comme shell de connexion. Le passage en
production demande au minimum les points 1 à 4 ci-dessus.

**Score : 6/10.** C'est une très bonne base (le confinement, `undo`, les types et les
secrets sont au-dessus de bash), mais elle est pénalisée par un piège qui supprime des
données et par des garde-fous d'audit que l'utilisateur peut désactiver lui-même.

## Mes scripts finaux

Tous ont été lancés depuis le dossier de test (`./srv/…` correspond au faux serveur).
En production, il faudrait remplacer les chemins relatifs par des chemins absolus (G10).

Crontab d'essai (simulée avec `env -i HOME=… PATH=/usr/bin:/bin`, stdin `/dev/null`) :

```cron
*/5 * * * * cd /opt/exploit && /usr/bin/vxs --require-trust scripts/surveillance.vxs --seuil 85 > /var/lib/exploit/surveillance.json 2>&1 || logger -t vxs "surveillance: code $?"
15 * * * *  cd /opt/exploit && API_TOKEN=$(cat /etc/exploit/token) /usr/bin/vxs --require-trust scripts/rapport_api.vxs
```

Codes obtenus : `surveillance.vxs` 0 (normal), 2 (seuil dépassé), 1 (erreur) ;
`rapport_api.vxs` 0, 3 (envoi refusé, 401), 1 (`API_TOKEN` absent).

### `surveillance.vxs`

```vxs
# Surveillance disque : espace, plus gros dossiers, alerte au-dessus d'un seuil.
needs {
    read ./srv
    time 30s
}

def taille_dossier(d: path) {
    ls $d --recursive -> where .type == "file" -> sum .size -> into size
}

def main(racine: path = ./srv/var, --seuil: float = 80.0, --top: int = 3) {
    let d = disk $racine
    let gros = ls $racine
        -> where .type == "dir"
        -> each { {dossier: .name, octets: (taille_dossier .path)} }
        -> sort .octets --desc
        -> first $top
    let alerte = $d.percent > $seuil
    let rapport = {
        date: (now -> format-date "%Y-%m-%dT%H:%M:%S"),
        racine: $racine,
        disque: $d,
        seuil: $seuil,
        alerte: $alerte,
        plus_gros: $gros
    }
    print ($rapport -> to json)
    if $alerte { exit 2 }
}
```

### `journaux.vxs`

```vxs
# Analyse d'un journal d'accès nginx (format combined) et du syslog.
needs {
    read ./srv/var/log
    time 2min
}

# Une ligne nginx -> record, ou null si la ligne est illisible.
def analyser(l: string) {
    let p = $l -> split " "
    if ($p -> length) < 10 { return null }
    let heure = $p.3 -> split ":"
    if ($heure -> length) < 2 { return null }
    let code = $p.8 -> into int ?
    if $code == null { return null }
    {ip: $p.0, heure: $heure.1, code: $code, chemin: $p.6}
}

def main(acces: path = ./srv/var/log/access.log, sys: path = ./srv/var/log/syslog, --top: int = 5) {
    let req = open $acces -> lines -> each { analyser $it } -> where $it != null
    let total = $req -> length
    let top_ip = $req -> group-by .ip -> sort .count --desc -> first $top -> select .group .count
    let codes = $req -> group-by .code -> sort .count --desc -> select .group .count
    let err_h = $req -> where .code >= 500 -> group-by .heure -> sort .group -> select .group .count
    let ssh = open $sys -> lines
        -> where ($it -> contains "Failed password")
        -> length
    let sys_err = open $sys -> lines
        -> where ($it -> matches '(?i)error|failure')
        -> each { {proc: (($it -> split " ").4 -> split "[" -> first -> replace ":" "")} }
        -> group-by .proc -> select .group .count
    print "Requêtes lues : $total"
    print "Top $top IP :"
    print $top_ip
    print "Codes HTTP :"
    print $codes
    print "Erreurs 5xx par heure :"
    print $err_h
    print "Échecs ssh : $ssh"
    print "Erreurs syslog par processus :"
    print $sys_err
}
```

### `deploiement.vxs`

```vxs
# Déploie une version dans le site : sauvegarde horodatée, copie, vérification.
needs {
    read  ./release
    write ./srv/var/www, ./srv/var/backups
    time  1min
}

def main(version: string, --cible: path = ./srv/var/www/site) {
    let src = "./release/$version"
    if not (exists $src) { error "version introuvable : $version" }
    let stamp = now -> format-date "%Y%m%d-%H%M%S"
    let sauvegarde = "./srv/var/backups/site-$stamp"
    print "Sauvegarde de $cible vers $sauvegarde"
    cp $cible $sauvegarde --recursive
    for f in (ls $src --recursive -> where .type == "file") {
        let dest = "$cible/$f.name"
        let dossier = $dest -> split "/" -> reverse -> skip 1 -> reverse -> join "/"
        mkdir $dossier --parents
        cp $f.path $dest --force
        print "  copié $f.name"
    }
    let page = open "$cible/index.html"
    if not ($page -> contains $version) { error "vérification échouée : index.html ne contient pas $version" }
    print "Déploiement $version terminé"
}
```

### `rapport_api.vxs`

```vxs
# Envoie le rapport de surveillance à l'API interne (lancé par cron).
needs {
    read ./srv
    web  127.0.0.1
    env  API_TOKEN
    time 30s
}

def main(--url: string = "http://127.0.0.1:8765") {
    let jeton = secret --env API_TOKEN
    let h = {Authorization: "Bearer $jeton"}
    print "jeton utilisé : $jeton"
    let d = disk ./srv
    let corps = {hote: "web01", percent: $d.percent, libre: $d.free}
    try {
        let r = http post "$url/metrics" $corps --headers $h --timeout 5s
        print "envoyé : $r.ok"
    } catch err {
        print "échec de l'envoi ($err.kind) : $err.message"
        exit 3
    }
    try {
        http get "$url/boom" --headers $h
    } catch err {
        print "erreur attendue ($err.kind) : $err.message"
    }
    let full = http get "$url/boom" --headers $h --full
    print "statut --full : $full.status"
}
```

