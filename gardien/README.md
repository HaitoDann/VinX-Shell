# Gardien — assistant de maintenance écrit en VXS

Un programme VXS en plusieurs fichiers qui surveille et entretient votre poste (Linux ou Windows).

## Commandes (version 1)

```
vxs gardien.vxs etat                     # tableau de bord : disque, sauvegardes, à nettoyer, alertes
vxs gardien.vxs sauver                   # sauvegarde datée (un zip par dossier) + rotation
vxs gardien.vxs sauver --liste           # liste des sauvegardes gardées
vxs gardien.vxs nettoyer                 # fichiers temporaires (demande confirmation)
vxs gardien.vxs nettoyer --telechargements   # + vieux fichiers du dossier Téléchargements
vxs gardien.vxs nettoyer --oui           # sans confirmation
vxs gardien.vxs historique --nombre 20   # dernières actions (base SQLite)
vxs --dry-run gardien.vxs nettoyer       # montre ce qui serait supprimé, ne touche à rien
```

Lancez-le depuis le dossier `gardien/` (il lit `./config.toml`).

## Réglages

Tout se règle dans `config.toml` : dossiers à sauvegarder, nombre de sauvegardes gardées,
extensions temporaires, âge des fichiers à nettoyer, seuils d'alerte.
Sans fichier de config, Gardien utilise des réglages par défaut.

## Sécurité

Le bloc `needs` de `gardien.vxs` limite ce que le programme peut faire : il ne peut écrire
que dans `~/.gardien`, Téléchargements et les dossiers temporaires. Toute suppression est
inscrite dans le journal d'audit de VXS et dans l'historique `~/.gardien/historique.db`.

## Organisation

- `gardien.vxs` : point d'entrée, commandes
- `lib/config.vxs`, `lib/affichage.vxs`, `lib/historique.vxs`
- `lib/sauvegarde.vxs`, `lib/nettoyage.vxs`, `lib/etat.vxs`

Feuille de route : v2 (ranger, doublons, restaurer), v3 (veille, rapport, planification).
