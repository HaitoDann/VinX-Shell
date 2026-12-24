# VXS dans VinX OS (Debian / Ubuntu)

VXS est livré comme **shell optionnel**. Il est installé et déclaré dans `/etc/shells`, mais le shell des utilisateurs ne change pas. Bash reste en place, et les scripts du système (`#!/bin/sh`, `#!/bin/bash`) ne sont pas touchés.

## Le paquet

Il est construit par la CI (artefact `vxs-deb`), ou à la main :

```bash
cargo install cargo-deb
cargo deb --target x86_64-unknown-linux-musl -o target/vxs_amd64.deb
```

Le binaire est statique : le même paquet fonctionne sur toutes les versions de Debian et d'Ubuntu.

| Fichier installé | Rôle |
|---|---|
| `/usr/bin/vxs` | le shell |
| `/etc/vxs/config.vxs` | configuration commune, chargée au démarrage du shell interactif (fichier de configuration : conservé lors des mises à jour) |
| `/usr/share/man/man1/vxs.1.gz` | `man vxs` |
| `/usr/share/doc/vxs/` | README, SECURITE, exemples |
| `/usr/share/vxs/vxs.tmLanguage.json` | grammaire de coloration, pour les éditeurs |

À l'installation, `add-shell /usr/bin/vxs` est lancé. À la désinstallation, c'est `remove-shell`.

## Pour l'utilisateur

```bash
sudo dpkg -i vxs_amd64.deb      # installer
chsh -s /usr/bin/vxs            # en faire son shell (prend effet à la prochaine connexion)
chsh -s /bin/bash               # revenir à bash
sudo apt remove vxs             # désinstaller (sudo apt purge vxs : supprime aussi /etc/vxs)
```

Avant `chsh`, il est conseillé d'essayer `vxs` dans un terminal. La fonction `prompt()` permet de garder une invite familière.

## L'invite VinX

```
ana@vinx ~/projets (main) ❯
ana@vinx ~/projets (main) ✗1 ❯       la dernière commande a échoué
ana@vinx ~/projets 12.3s ❯           la dernière commande a duré plus de 2 s
root@vinx /etc #                     administrateur
```

- Couleurs : utilisateur en vert, dossier en bleu, branche en violet, erreur en rouge. Elles sont désactivées si `NO_COLOR` est défini.
- La branche git est lue directement dans `.git/HEAD`, sans lancer git : l'invite reste instantanée.
- Pour la personnaliser, définissez `prompt()` dans `/etc/vxs/config.vxs` (pour tout le système) ou dans `~/.config/vxs/config.vxs` (pour soi) :

```vxs
def prompt() {
    let p = (prompt-info)      # {user, host, dir, git, status, duration, root}
    "[$p.user] $p.dir > "
}
```

## Comportement comme shell de connexion

- `-l` / `--login` et `-i` sont acceptés (`login`, `su -l`, `sudo -i`).
- `ssh machine commande` lance `vxs -c "commande"`. Une commande écrite pour sh est confiée à `/bin/sh` (et inscrite au journal d'audit) : `git`, `scp`, `rsync --server`, et toute ligne qui contient `&&`, `||`, `$(…)`, une redirection (`> fichier`, `2>`), un `|` vers un programme (`ls | grep x`) ou une variable sh (`$HOME`). Le reste est lu comme du VXS (`ssh machine 'ls /var/log | where .size > 1mb'`). En cas de doute, écrivez `ssh machine sh -c '…'`.
- **Les variables d'environnement** : à la connexion (console, `su -`, ssh interactif), VXS lit `/etc/profile` et `~/.profile` avec `/bin/sh` et reprend les variables qu'ils définissent (`PATH`, `LANG`, `DEPLOY_ENV`…). Comme bash, `ssh machine commande` ne les lit pas.

Pour cron, systemd, les codes de sortie et la rotation du journal : [docs/exploitation.md](docs/exploitation.md).

## Limites (prévues pour plus tard)

- VXS n'est pas compatible POSIX : il ne doit pas remplacer `/bin/sh`.
- Une seule architecture pour l'instant : amd64. Pour arm64, ajoutez la cible `aarch64-unknown-linux-musl` à la CI.
