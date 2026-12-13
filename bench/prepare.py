"""Prépare les données du benchmark : 3000 fichiers et un CSV de 200 000 lignes."""
import os, random, sys
base = sys.argv[1] if len(sys.argv) > 1 else "donnees"
random.seed(42)
os.makedirs(f"{base}/fichiers", exist_ok=True)
for i in range(3000):
    ext = random.choice(["log", "txt", "jpg", "csv"])
    with open(f"{base}/fichiers/f{i:04}.{ext}", "wb") as f:
        f.write(b"x" * random.randint(0, 8000))
villes = ["Paris", "Lyon", "Marseille", "Lille", "Nantes", "Bordeaux", "Toulouse", "Nice"]
with open(f"{base}/ventes.csv", "w") as f:
    f.write("id,ville,montant\n")
    for i in range(200_000):
        f.write(f"{i},{random.choice(villes)},{random.randint(1, 500)}\n")
