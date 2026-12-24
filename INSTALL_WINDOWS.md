# Installer VXS sous Windows et écrire un premier programme

Il faut Windows 10 ou 11.

## Le plus simple : l'installateur

1. Ouvrez https://github.com/HaitoDann/VinX-Shell/releases et téléchargez `VXS-Setup.exe` (dernière version).
2. Double-cliquez dessus. Aucun droit administrateur n'est demandé ; laissez cochée l'option « Ajouter au PATH ».
3. Windows peut afficher « Windows a protégé votre ordinateur » (le programme n'est pas encore signé) : cliquez sur *Informations complémentaires*, puis *Exécuter quand même*.
4. Ouvrez l'icône **VXS — éditeur** : un script de démonstration s'ouvre, F5 l'exécute, F1 affiche l'aide.

C'est tout. La suite de ce guide sert à installer à la main (sans installateur), ou à prendre une version en cours de développement, et à configurer VS Code.

## Installation manuelle (environ 10 minutes, compte GitHub nécessaire)

### 1. Télécharger VXS et l'extension VS Code

1. Ouvrez https://github.com/HaitoDann/VinX-Shell/actions et connectez-vous.
2. Cliquez sur la dernière exécution **verte** de la branche `main`.
3. En bas de la page, dans **Artifacts**, téléchargez :
   - `vxs-windows-x86_64` : le programme `vxs.exe` ;
   - `vxs-vscode` : l'extension `vxs-vscode.vsix`.
4. Décompressez les deux fichiers `.zip`.

### 2. Installer `vxs.exe`

Ouvrez **PowerShell** (menu Démarrer, tapez « PowerShell »), puis :

```powershell
mkdir $env:LOCALAPPDATA\vxs\bin -Force
Move-Item $HOME\Downloads\vxs-windows-x86_64\vxs.exe $env:LOCALAPPDATA\vxs\bin\ -Force
```

Ajoutez ce dossier au PATH. Ensuite, `vxs` fonctionne dans tous les terminaux :

```powershell
[Environment]::SetEnvironmentVariable("Path", [Environment]::GetEnvironmentVariable("Path", "User") + ";$env:LOCALAPPDATA\vxs\bin", "User")
```

**Fermez PowerShell et rouvrez-le**, puis vérifiez :

```powershell
vxs --version
```

Si Windows affiche « Windows a protégé votre ordinateur » (SmartScreen), c'est parce que le programme n'est pas signé. Cliquez sur **Informations complémentaires**, puis **Exécuter quand même**.

### 3. Installer l'extension VS Code

1. Dans VS Code, ouvrez la vue Extensions (`Ctrl+Shift+X`).
2. Cliquez sur `…` en haut à droite, puis **Install from VSIX…**.
3. Choisissez `vxs-vscode.vsix`.

L'extension apporte la coloration, des extraits de code (tapez `needs`, `main`, `each` puis Tab), et l'analyse à chaque enregistrement. Les erreurs sont soulignées, et l'ampoule propose d'ajouter le bon bloc `needs`.

### 4. Premier essai dans le terminal

```powershell
vxs
```

Puis tapez, ligne par ligne :

```
ls ~ -> sort .size --desc -> first 5
now -> format-date "%A %d %B"
range 1 10 -> each { $it * $it } -> sum
help
```

Tab complète les commandes, les chemins, les `$variables` et les `--options`. Quittez avec `exit`.

### 5. Premier programme

Créez un dossier `C:\vxs-essais` et ouvrez-le dans VS Code (**Fichier > Ouvrir le dossier**). Créez `bonjour.vxs` :

```vxs
# Mon premier programme VXS

needs {
    read ~
}

# Les 5 plus gros fichiers d'un dossier
def main(dossier: path = ~, --nombre: int = 5) {
    print "Les $nombre plus gros fichiers de $dossier :"
    ls $dossier
        -> where .type == "file"
        -> sort .size --desc
        -> first $nombre
        -> each { print "  -" .name "·" .size }
}
```

Dans le terminal de VS Code (`` Ctrl+` ``) :

```powershell
vxs bonjour.vxs
vxs bonjour.vxs ~\Documents --nombre 3
vxs bonjour.vxs --help
```

Maintenant, essayez un dossier hors de `~` :

```powershell
vxs bonjour.vxs C:\Windows
```

VXS refuse : « refusé : lecture de C:\Windows (ajoutez `read …` dans needs) ». Le programme n'a déclaré que `read ~` et ne peut rien lire d'autre. Ajoutez `read C:\Windows` dans le bloc `needs` et relancez : cette fois, ça passe.

Lancez aussi `vxs check bonjour.vxs` : il vérifie le programme sans l'exécuter, et si vous supprimez le bloc `needs`, il vous propose celui qui convient.

### 6. Voir un programme complet

Téléchargez le projet (sur GitHub : bouton **Code**, puis **Download ZIP**, en choisissant la branche ci-dessus), décompressez-le, et ouvrez le dossier dans VS Code. Puis :

```powershell
vxs examples\13_inventaire.vxs --help
vxs --dry-run examples\13_inventaire.vxs examples
vxs examples\13_inventaire.vxs examples --seuil 2kb --archive
```

Les autres exemples (`00_decouverte.vxs` à `12_web_et_donnees.vxs`) montrent chaque notion une par une. L'éditeur intégré se lance avec `vxs ide examples\07_fonctions.vxs` (F5 pour exécuter, F6 pour simuler).

## Désinstaller

```powershell
Remove-Item -Recurse $env:LOCALAPPDATA\vxs
```

Retirez aussi `…\vxs\bin` du PATH (Paramètres > Système > Informations système > Paramètres avancés > Variables d'environnement), et désinstallez l'extension dans VS Code.

## Différences avec Linux

Le langage est le même. La seule vraie différence porte sur la sécurité : un programme externe autorisé par `run` n'est pas enfermé par le système. VXS vous en avertit. Voir la section Windows du README.
