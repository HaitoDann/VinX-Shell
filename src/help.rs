//! Aide intégrée : `help`, `help <commande>`, `help <sujet>`.

/// (nom, usage, description, exemples)
pub const COMMANDS: &[(&str, &str, &str, &[&str])] = &[
    ("each", "… -> each [nom] { … }", "Exécute le bloc pour chaque élément ($it, ou le nom choisi) ; renvoie la liste des résultats.", &["ls . -> each { print .name }", "[1, 2, 3] -> each n { $n * 2 }"]),
    ("print", "print valeur…", "Affiche ses arguments séparés par un espace ; sans argument, affiche l'entrée du pipeline.", &["print \"Bonjour $nom\"", "ls . -> print"]),
    ("ls", "ls [chemin] [--all]", "Liste un dossier : une liste de records {name, type, size, modified, path} ; modified est une date (heure locale). --all inclut les fichiers cachés.", &["ls ~/docs", "ls . -> where .size > 1mb"]),
    ("clear", "clear", "Efface l'écran (cls fait la même chose).", &["clear"]),
    ("cls", "cls", "Efface l'écran (comme clear).", &["cls"]),
    ("now", "now", "La date et l'heure actuelles. Avec une durée : now - 7d (il y a une semaine).", &["print (now)", "ls . -> where .modified > now - 1d"]),
    ("sleep", "sleep durée", "Attend la durée donnée (ms, s, min, h, d).", &["sleep 2s", "sleep 500ms"]),
    ("cd", "cd [chemin]", "Change de dossier courant (sans argument : dossier personnel).", &["cd ~/projets"]),
    ("pwd", "pwd", "Renvoie le dossier courant.", &["print (pwd)"]),
    ("where", "… -> where condition", "Garde les éléments pour lesquels la condition est vraie. .champ désigne un champ de l'élément.", &["ls . -> where .size > 1mb and .type == \"file\""]),
    ("sort", "… -> sort [champ] [--desc]", "Trie une liste, éventuellement selon un champ.", &["ls . -> sort .size --desc"]),
    ("select", "… -> select champ…", "Ne garde que certains champs.", &["ls . -> select .name .size"]),
    ("first", "… -> first [n]", "Premier élément, ou les n premiers.", &["ls . -> sort .size --desc -> first 3"]),
    ("length", "… -> length", "Nombre d'éléments d'une liste (ou de caractères d'un texte).", &["ls . -> length"]),
    ("lines", "… -> lines", "Découpe un texte en liste de lignes.", &["git log --oneline -> lines -> first 5"]),
    ("trim", "… -> trim", "Retire les espaces au début et à la fin.", &["let b = git branch --show-current -> trim"]),
    ("describe", "describe [valeur]", "Donne le type d'une valeur.", &["describe 10kb"]),
    ("mkdir", "mkdir chemin… [--parents]", "Crée des dossiers. Demande fs.write. Journalisé.", &["mkdir ./sauvegarde --parents"]),
    ("rm", "rm chemin… [--recursive]", "Supprime. Un dossier demande --recursive ; / et le dossier personnel sont interdits. Demande fs.write. Journalisé.", &["rm ./vieux.log", "rm ./tmp --recursive"]),
    ("cp", "cp source destination [--recursive] [--force]", "Copie. N'écrase rien sans --force. Demande fs.read (source) et fs.write (destination). Journalisé.", &["cp ./a.txt ./sauvegarde"]),
    ("mv", "mv source destination [--force]", "Déplace ou renomme. Demande fs.write sur les deux. Journalisé.", &["mv ./brouillon.md ./final.md"]),
    ("save", "… -> save fichier [--append] [--force]", "Écrit l'entrée dans un fichier (texte tel quel, le reste en JSON). Demande fs.write. Journalisé.", &["ls . -> to json -> save ./liste.json"]),
    ("open", "open fichier [--raw]", "Lit un fichier : un .json est décodé, le reste donne du texte. Demande fs.read.", &["let conf = open ./conf.json"]),
    ("from", "… -> from json", "Décode du texte JSON.", &["'{\"a\": 1}' -> from json"]),
    ("to", "… -> to json", "Encode une valeur en JSON.", &["{nom: \"vxs\"} -> to json"]),
    ("error", "error message…", "Lève une erreur (attrapable par try).", &["if $n < 0 { error \"n doit être positif\" }"]),
    ("exit", "exit [code]", "Termine le script (code 0 à 255).", &["exit 1"]),
    ("sandbox", "sandbox", "État du confinement des programmes externes (Landlock sous Linux).", &["print (sandbox)"]),
    ("help", "help [commande ou sujet]", "Cette aide.", &["help ls", "help needs"]),
];

pub const TOPICS: &[(&str, &str)] = &[
    ("syntaxe", "\
Les bases de VXS
  ls ~/docs                     une commande et ses arguments
  let nom = \"Ana\"               créer une variable (let mut pour la modifier)
  print \"Bonjour $nom\"          insérer une variable dans un texte (${nom}.txt pour coller)
  ls . -> where .size > 1mb     -> transmet une valeur typée à l'étape suivante (| aussi)
  ls . -> each { print .name }  each : pour chaque élément ($it, ou each f { … })
  if $x > 3 { … } else { … }    conditions
  for f in (ls .) { … }         boucles ; ( … ) donne le résultat d'une commande
  # commentaire
Un pipeline peut continuer à la ligne suivante en commençant par ->.
.champ : champ de l'élément courant (dans where, each, sort, select).
Les opérateurs s'entourent d'espaces : $x > 3. ^nom force un programme externe.
Types : int (42), float (1.5), size (10kb, 2mb, 1kib), duration (500ms, 30s, 5min, 2h, 7d),
date (now, now - 7d), string, path (~/a, ./b, /c), bool, null, list ([1, 2]),
record ({nom: \"a\", n: 1})."),
    ("needs", "\
Permissions d'un script (facultatif, en tête du script)
  needs {
      read    ~/docs, ~/photos      lire sous ces chemins
      write   ~/backup              lire et écrire sous ce chemin
      run     git, gzip             programmes externes autorisés (* = tous)
      net                           réseau ouvert (fermé sinon)
      env     EDITOR                variables d'environnement transmises en plus du minimum
      time    5min                  durée maximale du script
      memory  512mb                 mémoire maximale d'un programme externe (Linux)
  }
  needs all                         tous les droits, dit explicitement
Sans needs, un script a tous les droits, comme en bash (tout est journalisé).
Avec needs, il n'a QUE ce qui est déclaré, vérifié par VXS et par le noyau (Landlock).
Mode strict (VXS_STRICT=1) : les scripts sans needs sont refusés.
`vxs check script.vxs` propose le bloc needs adapté. L'ancienne ligne `needs: …` reste acceptée."),
    ("erreurs", "\
Gestion des erreurs : toute erreur arrête le script, sauf :
  let c = open ./conf.json ?          ? : null au lieu d'une erreur
  let h = $c.host ?? \"localhost\"      ?? : valeur par défaut si null ou erreur
  try { … } catch err { print $err.message }
exit, Ctrl-C et la limite `time` ne sont jamais attrapés."),
    ("fonctions", "\
Fonctions
  def taille(dossier: path) {
      let mut total = 0b
      for f in (ls $dossier) { total = $total + $f.size }
      $total                       la dernière valeur est renvoyée (ou return)
  }
  def gros(seuil: size) { $in -> where .size > $seuil }    $in : entrée du pipeline
  print (taille ~/docs)
  ls . -> gros 1mb
Une fonction ne voit que ses paramètres, $in, $env et $args.
Types : any, bool, int, float, size, duration, date, string, path, list, record, nothing."),
    ("securite", "\
Ce que VXS protège
  - valeurs typées : une variable est toujours UN argument, jamais redécoupée ;
  - programmes lancés sans shell intermédiaire ;
  - needs vérifié par VXS et, sous Linux, par le noyau (Landlock) ;
  - environnement minimal transmis aux programmes d'un script ;
  - --dry-run et journal d'audit pour chaque action qui modifie le système ;
  - vxs trust : refuse un script modifié depuis sa validation."),
    ("outils", "\
Outils
  vxs check script.vxs     vérifie sans exécuter et propose le bloc needs
  vxs ide script.vxs       éditeur dans le terminal (F5 exécuter, F6 simuler, F8 needs)
  vxs trust script.vxs     valide un script ; --require-trust n'exécute que ceux-là
  ~/.config/vxs/config.vxs exécuté au démarrage du REPL ; def prompt() { … } change l'invite
  Ctrl-C                   interrompt la commande en cours"),
];

/// Texte d'aide ; `None` donne la liste générale.
pub fn help(topic: Option<&str>) -> Result<String, String> {
    let Some(t) = topic else {
        let mut s = String::from("Commandes intégrées (help <commande> pour le détail) :\n");
        for (name, _, desc, _) in COMMANDS {
            let short = desc.split(". ").next().unwrap_or(desc).trim_end_matches('.');
            s.push_str(&format!("  {name:<9} {short}\n"));
        }
        s.push_str("\nSujets : ");
        s.push_str(&TOPICS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", "));
        s.push_str("\nEn ligne de commande : vxs check, vxs trust, vxs ide (voir vxs --help).");
        return Ok(s);
    };
    if let Some((_, text)) = TOPICS.iter().find(|(n, _)| *n == t || (t == "sécurité" && *n == "securite")) {
        return Ok(text.to_string());
    }
    if let Some((name, usage, desc, ex)) = COMMANDS.iter().find(|(n, ..)| *n == t) {
        let mut s = format!("{name} — {desc}\n\nusage : {usage}\n\nexemples :\n");
        for e in *ex {
            s.push_str(&format!("  {e}\n"));
        }
        return Ok(s.trim_end().to_string());
    }
    Err(format!("aucune aide pour `{t}` ; tapez `help` pour la liste"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_is_documented() {
        for n in crate::builtins::NAMES {
            assert!(COMMANDS.iter().any(|(c, ..)| c == n), "pas d'aide pour {n}");
        }
    }

    #[test]
    fn examples_parse() {
        for (name, _, _, ex) in COMMANDS {
            for e in *ex {
                assert!(crate::parser::parse(e).is_ok(), "exemple invalide pour {name} : {e}");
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
}
