//! Syntaxe 1.0 : chaque règle gravée a son test.

use std::process::{Command, Stdio};

fn run(src: &str) -> (String, String, bool) {
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(["-c", src])
        .stdin(Stdio::null())
        .output()
        .expect("vxs");
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
        o.status.success(),
    )
}

fn ok(src: &str) -> String {
    let (o, e, ok) = run(src);
    assert!(ok, "{src}\n{e}");
    o
}

fn err(src: &str) -> String {
    let (_, e, ok) = run(src);
    assert!(!ok, "{src} aurait dû échouer");
    e
}

#[test]
fn r01_pipeline_fleche_et_barre() {
    assert_eq!(
        ok("[3, 1, 2] -> sort -> first"),
        ok("[3, 1, 2] | sort | first")
    );
}

#[test]
fn r03_tailles_norme() {
    assert_eq!(
        ok("print (1kb == 1000b); print (1kib == 1024b)"),
        "true\ntrue\n"
    );
}

#[test]
fn r04_calcul_dans_un_texte() {
    assert_eq!(
        ok("let n = 3; print \"Total : $($n * 2) fichiers, $n ok\""),
        "Total : 6 fichiers, 3 ok\n"
    );
    assert_eq!(
        ok("print \"[$(if true { \"oui\" } else { \"non\" })]\""),
        "[oui]\n"
    );
    assert_eq!(ok("print \"\\$(rien)\""), "$(rien)\n");
    // une seule chaîne, jamais redécoupée
    assert_eq!(
        ok("let t = \"a $(\"b c\") d\"; print ([$t] -> length)"),
        "1\n"
    );
    assert!(err("print \"a $(1 + ) b\"").contains("syntaxe"));
    assert!(err("print \"a $(1 + 2\"").contains("`)` attendu"));
}

#[test]
fn r05_division() {
    assert_eq!(
        ok("print (7 / 2); print (6 / 2); print (7 // 2); print (-7 // 2); print (10mb / 2)"),
        "3.5\n3.0\n3\n-4\n5.0 MB\n"
    );
    assert!(err("print (1 / 0)").contains("division par zéro"));
    assert!(err("print (1 // 0)").contains("division par zéro"));
    // dans une boucle compilée (bytecode) aussi
    assert_eq!(
        ok("let mut s = 0; for i in (range 1 5) { s = $s + $i // 2 }; print $s"),
        "6\n"
    );
}

#[test]
fn r06_prefixe_programme() {
    if cfg!(windows) {
        return;
    }
    assert_eq!(
        ok("!echo un; ^echo deux; print (1 != 2)"),
        "un\ndeux\ntrue\n"
    );
}

#[test]
fn r07_champ_facultatif() {
    assert_eq!(ok("let c = {a: 1}; print ($c.port? ?? 8080)"), "8080\n");
    assert!(err("let c = {a: 1}; print $c.port").contains("champ `port` absent"));
}

#[test]
fn r08_if_donne_une_valeur() {
    assert_eq!(
        ok("let t = if 2 > 1 { \"gros\" } else { \"petit\" }; print $t"),
        "gros\n"
    );
    assert_eq!(ok("let t = if false { 1 }; print ($t == null)"), "true\n");
}

#[test]
fn r09_position_dans_une_liste() {
    assert_eq!(
        ok("let l = [10, 20, 30]; print $l.0; print $l.-1; print ($l.5? ?? \"rien\")"),
        "10\n30\nrien\n"
    );
    assert!(err("let l = [1]; print $l.3").contains("hors de la liste"));
    assert_eq!(ok("let r = [{n: \"a\"}, {n: \"b\"}]; print $r.1.n"), "b\n");
}

#[test]
fn r10_virgules_obligatoires() {
    assert!(err("print [1 2 3]").contains("`,` ou `]` attendu"));
}

#[test]
fn r11_affichage_des_decimaux() {
    assert_eq!(
        ok("print 1.0; print (0.1 + 0.2); print 2.5"),
        "1.0\n0.3\n2.5\n"
    );
}

#[test]
fn r12_comparaison_stricte() {
    assert!(err("print (\"5\" == 5)").contains("into int"));
    assert!(err("print (\"5\" != 5)").contains("impossible de comparer"));
    assert_eq!(
        ok("print (null == 3); print (1 == 1.0); print (\"a\" == \"a\")"),
        "false\ntrue\ntrue\n"
    );
}
