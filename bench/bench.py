import os, subprocess, sys, csv, collections
t = sys.argv[1]
if t == "calcul":
    print(sum((i * i) % 7 for i in range(1, 1_000_001)))
elif t == "fichiers":
    tot = 0
    for e in os.scandir("donnees/fichiers"):
        if e.name.endswith(".log"):
            s = e.stat().st_size
            if s > 2000:
                tot += s
    print(tot)
elif t == "csv":
    c = collections.Counter()
    with open("donnees/ventes.csv") as f:
        for r in csv.DictReader(f):
            c[r["ville"]] += int(r["montant"])
    print(c.most_common(1)[0][0])
elif t == "processus":
    print(sum(1 for _ in range(300) if subprocess.run(["git", "--version"], capture_output=True).returncode == 0))
