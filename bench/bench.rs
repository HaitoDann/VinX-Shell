use std::collections::HashMap;
use std::process::Command;
fn main() {
    let t = std::env::args().nth(1).unwrap();
    match t.as_str() {
        "calcul" => println!("{}", (1..=1_000_000i64).map(|i| (i * i) % 7).sum::<i64>()),
        "fichiers" => {
            let mut tot = 0;
            for e in std::fs::read_dir("donnees/fichiers").unwrap() {
                let e = e.unwrap();
                if e.file_name().to_string_lossy().ends_with(".log") {
                    let s = e.metadata().unwrap().len();
                    if s > 2000 { tot += s; }
                }
            }
            println!("{tot}");
        }
        "csv" => {
            let txt = std::fs::read_to_string("donnees/ventes.csv").unwrap();
            let mut m: HashMap<&str, i64> = HashMap::new();
            for l in txt.lines().skip(1) {
                let mut p = l.split(',');
                p.next();
                let v = p.next().unwrap();
                *m.entry(v).or_default() += p.next().unwrap().parse::<i64>().unwrap();
            }
            println!("{}", m.into_iter().max_by_key(|x| x.1).unwrap().0);
        }
        "processus" => println!("{}", (0..300).filter(|_| Command::new("git").arg("--version").output().unwrap().status.success()).count()),
        _ => {}
    }
}
