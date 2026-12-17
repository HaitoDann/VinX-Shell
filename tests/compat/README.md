# Compatibilité 1.x

Chaque script `NN_nom.vxs` a sa sortie attendue dans `NN_nom.out` : la
sortie standard exacte, puis `[code N]`, le code de retour.

**Règle** : à partir de la 1.0, un `.out` ne change plus dans une version
1.x. Si un changement de VXS modifie une de ces sorties, c'est une rupture
de compatibilité : elle attend la 2.0 (voir CHANGELOG.md, « Numéros de
version »). Seule exception : la correction d'une faille de sécurité,
documentée dans SECURITE.md.

On peut AJOUTER des scripts à tout moment. Pour créer le `.out` d'un
nouveau script :

    VXS_COMPAT_BLESS=1 cargo test --test step24_compat

puis relire le `.out` créé avant de le valider. Les `.out` existants ne
sont jamais réécrits par cette commande.

Les messages d'erreur (sur la sortie d'erreur) ne sont pas figés : leur
formulation peut s'améliorer. Leur genre (`$e.kind`) et le code de retour,
eux, le sont.
