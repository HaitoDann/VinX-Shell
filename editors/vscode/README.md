# Extension VS Code pour VXS

- coloration syntaxique des fichiers `.vxs` ;
- extraits : `needs`, `def`, `if`, `ifelse`, `for`, `each`, `where`, `try`, `let` ;
- `vxs check` à chaque enregistrement : erreurs et avertissements soulignés,
  et correction rapide (ampoule) pour insérer le bloc `needs` proposé ;
- boutons ▶ dans la barre de l'éditeur : exécuter, ou simuler (`--dry-run`).

## Installation

Téléchargez `vxs-vscode.vsix` depuis les artefacts de la CI, puis :

    code --install-extension vxs-vscode.vsix

Ou, depuis ce dossier : `npx @vscode/vsce package` puis la même commande.

Réglages : `vxs.path` (chemin de l'exécutable, `vxs` par défaut) et
`vxs.checkOnSave`.
