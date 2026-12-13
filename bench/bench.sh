#!/usr/bin/env bash
# Benchmark VXS / Python / Rust : meilleur temps sur 3 essais.
# Usage : cd bench && ./bench.sh   (VXS compilé en --release)
set -e
cd "$(dirname "$0")"
[ -d donnees ] || python3 prepare.py
rustc -O -o ./bench_rs bench.rs
VXS=../target/release/vxs
best() { local b=999; for _ in 1 2 3; do s=$(date +%s.%N); "$@" >/dev/null 2>&1; e=$(date +%s.%N); b=$(echo "if ($e-$s < $b) $e-$s else $b" | bc); done; printf "%7.3f s" "$b"; }
printf "%-12s %10s %10s %10s\n" tâche VXS Python Rust
for t in calcul fichiers csv processus; do
  printf "%-12s %10s %10s %10s\n" "$t" "$(best $VXS $t.vxs)" "$(best python3 bench.py $t)" "$(best ./bench_rs $t)"
done
