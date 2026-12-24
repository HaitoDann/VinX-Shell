//! Aide intégrée : `help`, `help <commande>`, `help <sujet>`.

/// (nom, usage, description, exemples)
pub const COMMANDS: &[(&str, &str, &str, &[&str])] = &[
    ("each", "… -> each [--parallel [n]] [nom] { … }", "Exécute le bloc pour chaque élément ($it, ou le nom choisi) ; renvoie la liste des résultats. Avec --parallel, n éléments sont traités en même temps (par défaut : un par cœur) ; affichages et résultats restent dans l'ordre, la première erreur arrête tout, et les variables extérieures ne peuvent pas être modifiées.", &["ls . -> each { print .name }", "[1, 2, 3] -> each n { $n * 2 }", "$sites -> each --parallel 4 { http get $it }"]),
    ("print", "print valeur… [--err]", "Affiche ses arguments séparés par un espace ; sans argument, affiche l'entrée du pipeline. --err écrit sur la sortie d'erreur (comme echo … >&2).", &["print \"Bonjour $nom\"", "ls . -> print", "print --err \"attention : disque presque plein\""]),
    ("ls", "ls [chemin] [--all] [--recursive]", "Liste un dossier : une liste de records {name, type, size, modified, path} ; modified est une date (heure locale). --all inclut les fichiers cachés ; --recursive parcourt les sous-dossiers (name devient le chemin relatif, les liens ne sont pas suivis). Un motif (`*.jpg`, `rapport-?.txt`) filtre le dossier ; un fichier donne sa seule ligne.", &["ls ~/docs", "ls *.jpg", "ls . -> where .size > 1mb"]),
    ("history", "history [n] [--here] [--failed]", "L'historique structuré du REPL : une liste de {date, command, dir, duration, status} (status 0 = réussie). n : les n dernières ; --here : celles lancées dans ce dossier ; --failed : celles qui ont échoué. Les secrets y sont masqués.", &["history 20", "history --failed -> select .date .command .status", "history -> where .duration > 10s"]),
    ("jobs", "jobs", "Les tâches du REPL suspendues par Ctrl-Z ou laissées en arrière-plan : une liste de {id, state, command, pid}. Linux seulement (la console Windows ne sait pas suspendre un programme).", &["jobs", "jobs -> where .state == \"suspendu\""]),
    ("fg", "fg [n]", "Reprend au premier plan la tâche n (la dernière par défaut) : VXS attend sa fin, Ctrl-Z la suspend à nouveau.", &["fg", "fg 2"]),
    ("bg", "bg [n]", "La tâche n (la dernière par défaut) continue en arrière-plan ; VXS annonce sa fin avant l'invite suivante.", &["bg", "bg 1"]),
    ("clear", "clear", "Efface l'écran (cls fait la même chose).", &["clear"]),
    ("cls", "cls", "Efface l'écran (comme clear).", &["cls"]),
    ("now", "now", "La date et l'heure actuelles. Avec une durée : now - 7d (il y a une semaine).", &["print (now)", "ls . -> where .modified > now - 1d"]),
    ("sleep", "sleep durée", "Attend la durée donnée (ms, s, min, h, d).", &["sleep 2s", "sleep 500ms"]),
    ("cd", "cd [chemin]", "Change de dossier courant (sans argument : dossier personnel).", &["cd ~/projets"]),
    ("pwd", "pwd", "Renvoie le dossier courant.", &["print (pwd)"]),
    ("where", "… -> where condition", "Garde les éléments pour lesquels la condition est vraie. .champ désigne un champ de l'élément.", &["ls . -> where .size > 1mb and .type == \"file\""]),
    ("sort", "… -> sort [champ] [--desc]", "Trie une liste, éventuellement selon un champ.", &["ls . -> sort .size --desc"]),
    ("select", "… -> select champ…", "Ne garde que certains champs.", &["ls . -> select .name .size"]),
    ("first", "… -> first [n]", "Premier élément, ou les n premiers. Sur un flux, la lecture s'arrête dès qu'on a ce qu'il faut.", &["ls . -> sort .size --desc -> first 3"]),
    ("length", "… -> length", "Nombre d'éléments d'une liste (ou de caractères d'un texte).", &["ls . -> length"]),
    ("lines", "… -> lines", "Découpe un texte en liste de lignes. Juste après `open fichier` ou un programme externe, les lignes sont lues au fur et à mesure (flux, mémoire constante).", &["git log --oneline -> lines -> first 5"]),
    ("trim", "… -> trim [caractères]", "Retire les espaces (ou les caractères donnés) au début et à la fin.", &["let b = git branch --show-current -> trim", "\"kernel:\" -> trim \":\""]),
    ("describe", "describe [valeur]", "Donne le type d'une valeur.", &["describe 10kb"]),
    ("mkdir", "mkdir chemin… [--parents]", "Crée des dossiers. Demande write. Journalisé.", &["mkdir ./sauvegarde --parents"]),
    ("rm", "rm chemin… [--recursive]", "Supprime. Un dossier demande --recursive ; / et le dossier personnel sont interdits. Demande write. Journalisé.", &["rm ./vieux.log", "rm ./tmp --recursive"]),
    ("cp", "cp source destination [--recursive] [--force]", "Copie. N'écrase rien sans --force. Demande read (source) et write (destination). Journalisé.", &["cp ./a.txt ./sauvegarde"]),
    ("mv", "mv source destination [--force]", "Déplace ou renomme. Demande write sur les deux. Journalisé.", &["mv ./brouillon.md ./final.md"]),
    ("save", "… -> save fichier [--append] [--force]", "Écrit l'entrée dans un fichier. Le texte est écrit tel quel ; une valeur est encodée selon l'extension (.json, .csv, .yaml, .toml). Demande write. Journalisé.", &["ls . -> select .name .size -> save ./liste.csv"]),
    ("open", "open fichier [--raw]", "Lit un fichier : .json, .csv, .tsv, .toml, .yaml/.yml sont décodés, le reste donne du texte (--raw : toujours du texte). Demande read.", &["let conf = open ./conf.toml", "open ./ventes.csv -> sum .montant"]),
    ("from", "… -> from json|csv|tsv|toml|yaml", "Décode du texte dans ce format.", &["'{\"a\": 1}' -> from json"]),
    ("to", "… -> to json|csv|tsv|toml|yaml [--compact]", "Encode une valeur dans ce format. --compact : JSON sur une seule ligne. Les dates sont écrites en ISO 8601 (2026-12-24T09:00:00+01:00).", &["{nom: \"vxs\"} -> to json", "{t: now, etat: \"ok\"} -> to json --compact -> save ./metriques.jsonl --append"]),
    ("error", "error message…", "Lève une erreur (attrapable par try).", &["if $n < 0 { error \"n doit être positif\" }"]),
    ("exit", "exit [code]", "Termine le script (code 0 à 255).", &["exit 1"]),
    ("sandbox", "sandbox", "État du confinement des programmes externes (Landlock sous Linux).", &["print (sandbox)"]),
    ("help", "help [commande ou sujet]", "Cette aide.", &["help ls", "help needs"]),
    // ---- texte ----
    ("split", "… -> split [séparateur] [--regex]", "Découpe un texte en liste. Sans séparateur : sur les espaces.", &["\"a,b,c\" -> split \",\"", "\"un deux\" -> split"]),
    ("join", "… -> join [séparateur]", "Assemble une liste en un texte.", &["[\"a\", \"b\"] -> join \", \""]),
    ("replace", "… -> replace ancien nouveau [--regex]", "Remplace toutes les occurrences. Avec --regex, $1 reprend un groupe.", &["\"photo.jpeg\" -> replace \".jpeg\" \".jpg\"", "$t -> replace '(\\d+)' '[$1]' --regex"]),
    ("upper", "… -> upper", "Met en majuscules (texte ou liste de textes).", &["\"vxs\" -> upper"]),
    ("lower", "… -> lower", "Met en minuscules (texte ou liste de textes).", &["\"VXS\" -> lower"]),
    ("contains", "… -> contains valeur", "Vrai si le texte contient ce morceau, ou si la liste contient cette valeur.", &["ls . -> where (.name -> contains \"2026\")"]),
    ("starts-with", "… -> starts-with texte", "Vrai si le texte commence ainsi.", &["\"IMG_001.jpg\" -> starts-with \"IMG\""]),
    ("ends-with", "… -> ends-with texte", "Vrai si le texte finit ainsi.", &["ls . -> where (.name -> ends-with \".pdf\")"]),
    ("matches", "… -> matches regex", "Vrai si le texte correspond à l'expression régulière.", &["$date -> matches '^\\d{4}-\\d\\d-\\d\\d$'"]),
    ("parse", "… -> parse \"(?P<nom>…)…\"", "Découpe chaque ligne avec des groupes nommés : un record par ligne (null si la ligne ne correspond pas). Les champs sont du texte : convertissez avec into int.", &["open acces.log -> lines -> parse \"(?P<ip>\\\\S+) .* (?P<code>\\\\d{3})$\" -> where $in != null -> group-by .code"]),
    ("find", "… -> find regex", "Toutes les correspondances (ou le premier groupe ( ) de chacune).", &["open ./log.txt -> find 'ERREUR: (.*)'"]),
    // ---- nombres ----
    ("sum", "… -> sum [.champ]", "Somme de nombres, tailles ou durées.", &["[1, 2, 3] -> sum", "ls . -> sum .size"]),
    ("avg", "… -> avg [.champ]", "Moyenne.", &["ls . -> avg .size"]),
    ("min", "… -> min [.champ]", "Plus petite valeur.", &["[4, 2, 8] -> min"]),
    ("max", "… -> max [.champ]", "Plus grande valeur.", &["ls . -> max .modified"]),
    ("prompt-info", "prompt-info", "Informations de l'invite : {user, host, dir, git, status, duration, root}. Pour écrire sa propre fonction prompt() dans config.vxs.", &["def prompt() { let p = (prompt-info); \"$p.dir > \" }"]),
    ("exists", "exists chemin", "Vrai si le fichier ou le dossier existe. Demande read.", &["if (exists ~/.config/app.toml) { print \"configuré\" }"]),
    ("disk", "disk [chemin]", "Espace du disque qui contient le chemin : {total, free, used, percent}.", &["disk ~", "(disk ~).free"]),
    ("range", "range début fin [pas]", "Les entiers de début à fin inclus, produits à la demande (flux) : range 1 1000000000 -> first 3 est immédiat.", &["range 1 5", "range 0 100 10 -> sum"]),
    ("round", "… -> round [décimales]", "Arrondit un nombre.", &["3.14159 -> round 2"]),
    ("lock", "lock nom", "Un seul lancement à la fois : le verrou est gardé jusqu'à la fin du script (relâché même si VXS est tué). Un second lancement s'arrête avec une erreur. Pour cron et systemd.", &["lock sauvegarde"]),
    ("setenv", "setenv NOM valeur", "Définit une variable d'environnement pour les programmes lancés ensuite (comme export NOM=valeur en bash). Un script avec needs doit déclarer env NOM ; PATH, LD_* et DYLD_* ne se changent pas dans un script confiné.", &["setenv GIT_PAGER cat", "!git log"]),
    ("call", "call $closure [arguments…]", "Appelle une closure { |x| … } ; l'entrée du pipeline est le premier argument.", &["let double = { |x| $x * 2 }", "call $double 21", "5 -> call $double"]),
    ("wasm", "wasm fichier.wasm fonction [arguments…]", "Appelle une fonction d'un module WebAssembly, dans un bac à sable : le module ne peut que calculer sur des nombres (ni fichiers, ni réseau, ni programmes). Demande read sur le fichier.", &["wasm ./calcul.wasm add 40 2"]),
    ("sqrt", "… -> sqrt", "Racine carrée.", &["16 -> sqrt"]),
    ("pow", "… -> pow exposant", "Puissance.", &["2 -> pow 10"]),
    ("median", "… -> median [.champ]", "Valeur du milieu (médiane).", &["[3, 1, 2] -> median", "ls . -> median .size"]),
    ("zip", "… -> zip [liste]", "Associe deux listes élément par élément.", &["[1, 2] -> zip [\"a\", \"b\"]"]),
    ("chunk", "… -> chunk taille", "Découpe une liste en paquets.", &["range 1 10 -> chunk 3"]),
    ("flatten", "… -> flatten", "Aplatit une liste de listes d'un niveau.", &["[[1, 2], [3]] -> flatten"]),
    ("http", "http get|post|put|patch|delete URL [corps] [--headers {…}] [--full] [--timeout 30s]", "Requête web. Le site doit être autorisé (`web site.com` dans needs). Le JSON est décodé ; un code 4xx/5xx est une erreur, sauf avec --full qui renvoie {status, headers, body}.", &["http get https://api.github.com/repos/rust-lang/rust -> select .stargazers_count", "http post https://exemple.com/api {nom: \"Ada\"}"]),
    ("sqlite", "sqlite fichier.db \"SQL avec des ?\" valeurs…", "Interroge une base SQLite. Les ? reçoivent les valeurs (pas d'injection possible). Un SELECT renvoie une table ; une modification renvoie {changes} et est journalisée.", &["sqlite notes.db \"SELECT * FROM notes WHERE auteur = ?\" $nom", "sqlite notes.db \"INSERT INTO notes VALUES (?, ?)\" 1 \"bonjour\""]),
    ("archive", "archive create dest.zip source… | extract fichier dossier | list fichier [--force]", "Crée, liste ou extrait des archives .zip, .tar, .tar.gz. Rien n'est écrit hors du dossier d'extraction ; les liens sont refusés.", &["archive create sauvegarde.tar.gz ./docs", "archive list sauvegarde.tar.gz", "archive extract sauvegarde.tar.gz ./restaure"]),
    ("secret", "secret \"texte\" | … -> secret | secret --env NOM | secret --ask \"Question\"", "Crée une valeur secrète (mot de passe, jeton). Elle n'est jamais affichée, ni écrite dans le journal d'audit ou un fichier (******). Un texte construit avec un secret (\"Bearer $jeton\") est un secret. Les programmes externes et http reçoivent le vrai texte. --env lit une variable d'environnement (autorisée par needs), --ask la demande au clavier sans l'afficher.", &["let jeton = (secret --env API_TOKEN)", "http get https://api.exemple.com --headers {Authorization: \"Bearer $jeton\"}", "!mysql -u admin --password $mdp"]),
    ("reveal", "secret -> reveal", "Le texte d'un secret, pour une commande qui attend du texte. Il reste masqué dans ce que VXS affiche et journalise.", &["$jeton -> reveal -> length"]),
    ("input", "input \"Question\" [--secret]", "Pose une question et renvoie la réponse (masquée avec --secret).", &["let nom = (input \"Votre nom ?\")"]),
    ("confirm", "confirm \"Question\"", "Demande oui/non (non par défaut). Renvoie un booléen.", &["if (confirm \"Tout supprimer ?\") { rm ./tmp --recursive }"]),
    ("choose", "liste -> choose \"Titre\"", "Affiche un menu numéroté et renvoie l'élément choisi.", &["let f = (ls *.txt -> choose \"Quel fichier ?\")"]),
    // ---- listes ----
    ("reverse", "… -> reverse", "Inverse une liste (ou un texte).", &["ls . -> sort .size -> reverse"]),
    ("uniq", "… -> uniq [.champ] [--count]", "Retire les doublons, en gardant le premier. --count compte chaque valeur : une liste de {value, count} (comme sort | uniq -c).", &["[1, 1, 2] -> uniq", "open acces.log -> lines -> uniq --count -> sort .count --desc"]),
    ("last", "… -> last [n]", "Dernier élément, ou les n derniers.", &["ls . -> sort .modified -> last 3"]),
    ("skip", "… -> skip [n]", "Saute les n premiers éléments (1 par défaut).", &["open ./data.csv --raw -> lines -> skip 1"]),
    ("group-by", "… -> group-by [.champ]", "Regroupe par valeur du champ (ou par valeur, sans champ) : une liste de {group, count, items}.", &["ls . -> group-by .type", "[\"a\", \"b\", \"a\"] -> group-by"]),
    // ---- dates et conversions ----
    ("date", "date texte", "Lit une date : 2026-03-01, 2026-03-01 14:30, 2026-03-01T14:30:00Z.", &["date \"2026-03-01\"", "ls . -> where .modified > (date \"2026-01-01\")"]),
    ("format-date", "… -> format-date motif", "Écrit une date : %d jour, %m mois, %Y année, %H heure, %M minute, %A jour de la semaine.", &["now -> format-date \"%d/%m/%Y %H:%M\""]),
    ("into", "… -> into type", "Conversion explicite : int, float, string, size, duration, date.", &["\"42\" -> into int", "\"2mb\" -> into size"]),
];

pub const TOPICS: &[(&str, &str)] = &[
    (
        "modules",
        "\
Modules et distribution
  use ./lib/outils.vxs     un fichier du projet
  use meteo                un module installé (vxs_modules/meteo/)

  vxs add https://github.com/ana/vxs-meteo@v1.2
      télécharge, affiche les droits que le module utilisera, demande
      confirmation, installe et épingle le commit dans vxs.lock
  vxs install              réinstalle exactement vxs.lock (refuse un contenu différent)
  vxs modules              liste, et signale un module modifié
  vxs remove meteo

  vxs build script.vxs -o outil
      un seul exécutable : vxs, le script et ses modules ; s'utilise sans VXS
  vxs convert script.sh -o script.vxs
      traduit du bash ; « # À TRADUIRE » et « # DANGER » marquent le reste

Modules : ranger son code dans plusieurs fichiers
  use ./outils.vxs            charge les def du fichier (chemin relatif au script)
Un module ne contient que des def (et des use) ; il ne déclare pas de needs.
Chaque module n'est chargé qu'une fois ; deux fonctions de même nom sont refusées.
Point d'entrée d'un script :
  # Range un dossier.               ce commentaire devient l'aide
  def main(dossier: path = ., --force, --max: int = 5) { … }
VXS appelle main avec les arguments : vxs range.vxs ~/Téléchargements --max 3
et génère l'aide : vxs range.vxs --help",
    ),
    (
        "undo",
        "\
Annuler la dernière exécution : vxs undo
  rm, mv, cp --force et save passent par une corbeille propre à chaque
  exécution (un script, vxs -c, ou une ligne du REPL).
  vxs undo              remet tout comme avant la dernière exécution
  vxs undo --dry-run    montre ce qui serait fait
  vxs undo --list       liste les exécutions gardées
  Rien n'est écrasé : un fichier recréé ou modifié depuis est gardé.
  Réglages : VXS_TRASH_DAYS (7 jours), VXS_TRASH_MAX (1gb ; un élément plus
  gros est supprimé définitivement, avec un avertissement), VXS_TRASH_RUNS
  (50 exécutions), VXS_TRASH_DIR, et VXS_UNDO=0 pour désactiver.",
    ),
    (
        "flux",
        "\
Pipelines en flux
  Les éléments circulent un par un : mémoire constante, arrêt anticipé.
  open gros.log -> lines -> where ($it -> contains \"ERR\") -> first 10
  range 1 10000000000 -> where $it % 7 == 0 -> first 3
  !journalctl -f -> lines -> where ($it -> contains \"sshd\")
  for l in (open ventes.csv -> where .montant > 100) { print $l.client }

  Produisent un flux : range, ls --recursive, open x.csv/.tsv,
                       open fichier -> lines, !programme -> lines
  Lisent un flux     : where, each, first, length, sum, for
  Ont besoin de tout : sort, group-by, reverse… (ils reçoivent la liste)

  Les blocs each / where / for faits d'expressions, de let et de if sont
  compilés en bytecode (variables numérotées, calcul entier direct) :
  plusieurs fois plus rapides, même résultat. VXS_VM=0 les interprète.",
    ),
    (
        "syntaxe",
        "\
Les bases de VXS
  ls ~/docs                     une commande et ses arguments
  let nom = \"Ana\"               créer une variable (let mut pour la modifier)
  print \"Bonjour $nom\"          insérer une variable dans un texte (${nom}.txt pour coller)
  ls . -> where .size > 1mb     -> transmet une valeur typée à l'étape suivante (| aussi)
  ls . -> each { print .name }  each : pour chaque élément ($it, ou each f { … })
  if $x > 3 { … } else { … }    conditions
  for f in (ls .) { … }         boucles ; ( … ) donne le résultat d'une commande
  let gros = { |f| $f.size > 1mb }   closure : ls . -> where $gros, call $gros $f
  match $t { \"a\", \"b\" { … } else { … } }  choisit un cas selon la valeur
  while $n < 10 { … }           tant que ; break sort de la boucle, continue passe au tour suivant
  # commentaire
Un pipeline peut continuer à la ligne suivante en commençant par ->.
.champ : champ de l'élément courant (dans where, each, sort, select).
Les opérateurs s'entourent d'espaces : $x > 3. !nom force un programme externe (^nom aussi).
  \"Total : $($n * 2)\"           un calcul dans un texte
  let t = if $a { 1 } else { 2 }  if donne une valeur
  $l.0  $l.-1  $c.port?         élément par position, dernier ; ? : null s'il manque
  7 / 2 = 3.5   7 // 2 = 3      division exacte, division entière
Comparer deux types différents (\"5\" == 5) est une erreur, sauf avec null.
Types : int (42), float (1.5), size (10kb, 2mb, 1kib), duration (500ms, 30s, 5min, 2h, 7d),
date (now, now - 7d), string, path (~/a, ./b, /c), bool, null, list ([1, 2]),
record ({nom: \"a\", n: 1}).",
    ),
    (
        "needs",
        "\
Permissions d'un script (facultatif, en tête du script)
  needs {
      read    ~/docs, ~/photos      lire sous ces chemins
      write   ~/backup              lire et écrire sous ce chemin
      run     git, gzip             programmes externes autorisés (* = tous)
      net                           réseau ouvert (fermé sinon)
      web     api.github.com        accès web à ce site seulement (http)
      env     EDITOR                variables d'environnement transmises en plus du minimum
      time    5min                  durée maximale du script
      memory  512mb                 mémoire maximale d'un programme externe (Linux et Windows)
  }
  needs all                         tous les droits, dit explicitement
Sans needs, un script a tous les droits, comme en bash (tout est journalisé).
Avec needs, il n'a QUE ce qui est déclaré, vérifié par VXS et par le noyau (Landlock).
Mode strict (VXS_STRICT=1) : les scripts sans needs sont refusés.
`vxs check script.vxs` propose le bloc needs adapté. L'ancienne ligne `needs: …` reste acceptée.",
    ),
    (
        "erreurs",
        "\
Gestion des erreurs : toute erreur arrête le script, sauf :
  let c = open ./conf.json ?          ? : null au lieu d'une erreur
  let h = $c.host ?? \"localhost\"      ?? : valeur par défaut si null ou erreur
  try { … } catch err { print $err.message }
exit, Ctrl-C et la limite `time` ne sont jamais attrapés.",
    ),
    (
        "fonctions",
        "\
Fonctions
  def taille(dossier: path) {
      ls $dossier -> sum .size     la dernière valeur est renvoyée (ou return)
  }
  def gros(seuil: size = 1mb) { $in -> where .size > $seuil }    $in : entrée du pipeline
  def copier(src: path, dst: path, --force, --max: int = 10) { … }
  print (taille ~/docs)
  ls . -> gros               seuil prend sa valeur par défaut
  copier ./a ./b --force --max 3
Paramètre = valeur : facultatif. --nom : interrupteur (vrai s'il est donné).
--nom: type = valeur : option avec valeur.
Une fonction ne voit que ses paramètres, $in, $env, $args et $vxs ({version, os, dry_run, script_dir}), $script_dir.
Appel d'une fonction : `ma-fonction a b`, ou `(ma-fonction a b)` dans une expression.
Types : any, bool, int, float, size, duration, date, string, path, list, record, nothing.",
    ),
    (
        "securite",
        "\
Ce que VXS protège
  - valeurs typées : une variable est toujours UN argument, jamais redécoupée ;
  - programmes lancés sans shell intermédiaire ;
  - needs vérifié par VXS et par le noyau : Landlock + seccomp sous Linux
    (sans `net`, ni TCP ni UDP), Job Object sous Windows ;
  - vxs undo : rm, mv, cp --force et save sont annulables (help undo) ;
  - secret : une valeur jamais affichée ni journalisée (help secret) ;
  - environnement minimal transmis aux programmes d'un script ;
  - --dry-run et journal d'audit pour chaque action qui modifie le système ;
  - vxs trust : refuse un script modifié depuis sa validation.",
    ),
    (
        "outils",
        "\
Outils
  vxs check script.vxs     vérifie sans exécuter et propose le bloc needs
  vxs ide script.vxs       éditeur et console (F5 exécuter, F6 simuler, F2 console)
  vxs trust script.vxs     valide un script ; --require-trust n'exécute que ceux-là
  ~/.config/vxs/config.vxs exécuté au démarrage du REPL ; def prompt() { … } change l'invite
  Ctrl-C                   interrompt la commande en cours",
    ),
];

/// Texte d'aide ; `None` donne la liste générale.
/// Options (`--x`) qu'une commande intégrée accepte, d'après son aide.
/// `None` si la commande n'a pas d'aide.
pub fn flags(cmd: &str) -> Option<Vec<String>> {
    let (_, usage, _, ex) = COMMANDS.iter().find(|(n, ..)| *n == cmd)?;
    let mut out: Vec<String> = Vec::new();
    for text in std::iter::once(usage).chain(ex.iter()) {
        for (i, _) in text.match_indices("--") {
            let f: String = text[i + 2..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !f.is_empty() && !out.contains(&f) {
                out.push(f);
            }
        }
    }
    Some(out)
}

/// Fiches des mots du langage : `help for`, `help if`… (français, anglais).
const KEYWORDS: &[(&str, &str, &str)] = &[
    ("let", "let — crée une variable.\n\n  let n = 3\n  let mut total = 0      mut : la variable peut changer\n  total = $total + $n    on la modifie sans let\n  let fichiers = (ls .)  ( … ) : le résultat d'une commande",
            "let — creates a variable.\n\n  let n = 3\n  let mut total = 0      mut: the variable can change\n  total = $total + $n    change it without let\n  let files = (ls .)     ( … ): the result of a command"),
    ("if", "if — condition.\n\n  if $n > 3 { print grand } else if $n > 1 { print moyen } else { print petit }\n  let t = if $n > 3 { \"grand\" } else { \"petit\" }   if donne une valeur\nLes opérateurs s'entourent d'espaces : $n > 3. Une commande va entre parenthèses : if (ls . -> length) > 3 { … }",
           "if — condition.\n\n  if $n > 3 { print big } else if $n > 1 { print medium } else { print small }\n  let t = if $n > 3 { \"big\" } else { \"small\" }   if gives a value\nPut spaces around operators: $n > 3. A command goes in parentheses: if (ls . -> length) > 3 { … }"),
    ("for", "for — boucle sur une liste.\n\n  for f in (ls .) { print $f.name }\n  for n in [1, 2, 3] { print $n }\n  for i in (range 1 10) { … }\nbreak sort de la boucle, continue passe au tour suivant.",
            "for — loop over a list.\n\n  for f in (ls .) { print $f.name }\n  for n in [1, 2, 3] { print $n }\n  for i in (range 1 10) { … }\nbreak leaves the loop, continue skips to the next turn."),
    ("while", "while — répète tant que la condition est vraie.\n\n  let mut i = 0\n  while $i < 3 { i = $i + 1 }\nbreak sort de la boucle, continue passe au tour suivant.",
              "while — repeats while the condition is true.\n\n  let mut i = 0\n  while $i < 3 { i = $i + 1 }\nbreak leaves the loop, continue skips to the next turn."),
    ("match", "match — choisit un cas selon une valeur.\n\n  match $f.type {\n      \"file\" { print fichier }\n      \"dir\", \"link\" { print dossier }\n      else { print autre }\n  }",
              "match — picks a case by value.\n\n  match $f.type {\n      \"file\" { print file }\n      \"dir\", \"link\" { print folder }\n      else { print other }\n  }"),
    ("def", "def — définit une fonction.\n\n  def carre(x: int) { $x * $x }\n  print (carre 4)\n  def ranger(dossier: path = ., --force) { … }   paramètre par défaut, option\nLa dernière valeur est le résultat ; return la renvoie plus tôt. Voir help fonctions.",
            "def — defines a function.\n\n  def square(x: int) { $x * $x }\n  print (square 4)\n  def tidy(folder: path = ., --force) { … }   default value, option\nThe last value is the result; return gives it earlier. See help functions."),
    ("try", "try — attrape une erreur.\n\n  try { rm ./vieux.log } catch err { print \"raté : $err.message\" }\nSans try, toute erreur arrête le script. `commande ?` donne null au lieu d'une erreur. Voir help erreurs.",
            "try — catches an error.\n\n  try { rm ./old.log } catch err { print \"failed: $err.message\" }\nWithout try, any error stops the script. `command ?` gives null instead of an error. See help errors."),
];
pub fn help(topic: Option<&str>) -> Result<String, String> {
    let en = crate::i18n::english();
    // description d'une commande dans la langue choisie
    let desc_of = |name: &str, fr: &'static str| -> &'static str {
        if en {
            if let Some((_, d)) = crate::help_en::DESC.iter().find(|(n, _)| *n == name) {
                return d;
            }
        }
        fr
    };
    let topic_names: Vec<&str> = if en {
        crate::help_en::TOPICS.iter().map(|(_, n, _)| *n).collect()
    } else {
        TOPICS.iter().map(|(n, _)| *n).collect()
    };
    let Some(t) = topic else {
        let mut s = String::from(if en {
            "Built-in commands (help <command> for details):\n"
        } else {
            "Commandes intégrées (help <commande> pour le détail) :\n"
        });
        for (name, _, desc, _) in COMMANDS {
            let desc = desc_of(name, desc);
            let short = desc
                .split(". ")
                .next()
                .unwrap_or(desc)
                .trim_end_matches('.');
            s.push_str(&format!("  {name:<9} {short}\n"));
        }
        s.push_str(if en { "\nTopics: " } else { "\nSujets : " });
        s.push_str(&topic_names.join(", "));
        s.push_str(if en {
            "\nLanguage words: let, if, for, while, match, def, try (help for, …)."
        } else {
            "\nMots du langage : let, if, for, while, match, def, try (help for, …)."
        });
        s.push_str(if en {
            "\nOn the command line: vxs check, vxs trust, vxs ide (see vxs --help)."
        } else {
            "\nEn ligne de commande : vxs check, vxs trust, vxs ide (voir vxs --help)."
        });
        return Ok(s);
    };
    // les noms français et anglais des sujets marchent dans les deux langues
    if let Some((fr, _, text)) = crate::help_en::TOPICS
        .iter()
        .find(|(fr, enn, _)| *fr == t || *enn == t || (t == "sécurité" && *fr == "securite"))
    {
        if en {
            return Ok(text.to_string());
        }
        if let Some((_, text)) = TOPICS.iter().find(|(n, _)| n == fr) {
            return Ok(text.to_string());
        }
    }
    if let Some((name, usage, desc, ex)) = COMMANDS.iter().find(|(n, ..)| *n == t) {
        let desc = desc_of(name, desc);
        let mut s = if en {
            format!(
                "{name} — {desc}\n\nusage: {}\n\nexamples:\n",
                english_usage(usage)
            )
        } else {
            format!("{name} — {desc}\n\nusage : {usage}\n\nexemples :\n")
        };
        for e in *ex {
            s.push_str(&format!("  {e}\n"));
        }
        return Ok(s.trim_end().to_string());
    }
    if let Some((_, fr, en_text)) = KEYWORDS.iter().find(|(k, ..)| *k == t) {
        return Ok(if en { en_text } else { fr }.to_string());
    }
    if matches!(t, "else" | "in") {
        return help(Some(if t == "else" { "if" } else { "for" }));
    }
    if matches!(t, "break" | "continue") {
        return help(Some("while"));
    }
    if t == "catch" {
        return help(Some("try"));
    }
    if t == "mut" {
        return help(Some("let"));
    }
    Err(crate::i18n::tr(&format!(
        "aucune aide pour `{t}` ; tapez `help` pour la liste"
    )))
}

/// Mots français des usages (`[chemin]`…) en anglais.
fn english_usage(usage: &str) -> String {
    const WORDS: &[(&str, &str)] = &[
        ("chemin", "path"),
        ("fichier", "file"),
        ("dossier", "folder"),
        ("texte", "text"),
        ("nom", "name"),
        ("champ", "field"),
        ("durée", "duration"),
        ("valeur", "value"),
        ("début", "start"),
        ("fin", "end"),
        ("pas", "step"),
        ("motif", "pattern"),
        ("séparateur", "separator"),
        ("requête", "query"),
        ("liste", "list"),
        ("bloc", "block"),
        ("méthode", "method"),
        ("corps", "body"),
        ("taille", "size"),
        ("ancien", "old"),
        ("nouveau", "new"),
        ("commande", "command"),
        ("décimales", "decimals"),
        ("ou", "or"),
        ("sujet", "topic"),
    ];
    let re = regex::Regex::new(r"[\p{L}]+").expect("motif");
    re.replace_all(usage, |c: &regex::Captures| {
        let w = &c[0];
        WORDS
            .iter()
            .find(|(fr, _)| *fr == w)
            .map_or(w.to_string(), |(_, en)| en.to_string())
    })
    .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_is_documented() {
        for n in crate::builtins::all_names() {
            assert!(
                COMMANDS.iter().any(|(c, ..)| *c == n),
                "pas d'aide pour {n}"
            );
        }
    }

    #[test]
    fn examples_parse() {
        for (name, _, _, ex) in COMMANDS {
            for e in *ex {
                assert!(
                    crate::parser::parse(e).is_ok(),
                    "exemple invalide pour {name} : {e}"
                );
            }
        }
    }

    #[test]
    fn topics_and_errors() {
        assert!(help(None).unwrap().contains("ls"));
        assert!(help(Some("needs")).unwrap().contains("run"));
        assert!(help(Some("ls")).unwrap().contains("usage : ls"));
        assert!(help(Some("inconnu")).is_err());
    }

    #[test]
    fn english_help_is_complete() {
        for (name, ..) in COMMANDS {
            assert!(
                crate::help_en::DESC.iter().any(|(n, _)| n == name),
                "pas d'aide anglaise pour {name}"
            );
        }
        for (n, _) in TOPICS {
            assert!(
                crate::help_en::TOPICS.iter().any(|(fr, ..)| fr == n),
                "pas de sujet anglais pour {n}"
            );
        }
    }
}
