#!/usr/bin/env bash
# Mesure VXS, Python et Lua sur les mêmes programmes (meilleur de 3).
set -e
cd "$(dirname "$0")"
V=${VXS:-../../target/release/vxs}
export VXS_UNDO=0 VXS_AUDIT_LOG=$(mktemp)
best() { python3 -c '
import subprocess, sys, time
ts = []
for _ in range(3):
    t = time.perf_counter()
    subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL, check=True)
    ts.append(time.perf_counter() - t)
print(f"{min(ts):.3f}")' "$@"; }
LUA=$(command -v lua5.4 || command -v lua)
printf "%-10s %8s %8s %8s\n" programme VXS Python Lua
for f in boucle pipeline fib texte tri; do
    l=$f; [ "$f" = pipeline ] && l=boucle
    printf "%-10s %8s %8s %8s\n" "$f" "$(best "$V" $f.vxs)" "$(best python3 $f.py)" "$(best "$LUA" $l.lua)"
done
