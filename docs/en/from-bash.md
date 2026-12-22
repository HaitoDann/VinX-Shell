# Coming from bash

This guide shows the VXS equivalent of bash habits. The general idea: in
bash everything is text that you split; in VXS commands exchange **typed
values** (numbers, sizes, dates, lists, records).

`vxs convert script.sh -o script.vxs` translates an existing bash script and
marks with `# À TRADUIRE` (to translate) and `# DANGER` what needs a manual
review.

## Bash pitfalls that disappear

| bash | The problem | VXS |
|---|---|---|
| `rm $f` | a name with spaces becomes two files | `rm $f`: always one argument |
| `cmd1; cmd2` | `cmd2` runs even if `cmd1` fails (without `set -e`) | any error stops the script |
| `cat f \| grep x \| cut -d, -f2` | fragile text splitting | `open f.csv -> where .col == "x"` |
| `[ $a -gt 5 ]` | brackets, spaces, forgotten quotes | `if $a > 5 { … }` |
| `eval "$cmd"` | code injection | does not exist |
| `curl … \| sh` | runs what it downloads | `vxs convert` marks it `# DANGER` |

## Correspondence table

| bash | VXS |
|---|---|
| `name="Ana"` | `let name = "Ana"` |
| `echo "Hello $name"` | `print "Hello $name"` |
| `echo "${name}.txt"` | `print "${name}.txt"` |
| `$(command)` | `(command)` or `"$( … )"` inside a text |
| `$((a + 1))` | `$a + 1` |
| `$((7 / 2))` → 3 | `7 // 2` → 3 (and `7 / 2` → 3.5) |
| `if [ -f x ]; then … fi` | `if (exists x) { … }` |
| `for f in *.txt; do … done` | `for f in (ls *.txt) { … }` |
| `while [ $n -lt 10 ]; do … done` | `while $n < 10 { … }` (with `break`, `continue`) |
| `while read l; do … done < f` | `open f -> lines -> each { … }` |
| `cmd \|\| echo "failed"` | `try { cmd } catch err { print "failed" }` |
| `${VAR:-default}` | `$env.VAR ?? "default"` |
| `$1`, `$@` | `def main(a: string) { … }` or `$args` |
| `function f() { … }` | `def f(x: int) { … }` |
| `ls -la` | `ls . --all` |
| `ls *.log` | `ls *.log` (pattern on the last path element) |
| `a && b` | `a` then `b` on the next line (or `a; b`): an error already stops the script |
| `a \|\| b` | `try { a } catch { b }` |
| `cmd > f`, `2>/dev/null` | `cmd -> save f`; `try { … } catch { … }` |
| `find . -name "*.log"` | `ls . --recursive -> where (.name -> ends-with ".log")` |
| `du -sh folder` | `ls folder --recursive -> sum .size` |
| `wc -l f` | `open f -> lines -> length` |
| `head -n 5` | `first 5` |
| `tail -n 5` | `last 5` |
| `sort -u` | `sort -> uniq` |
| `grep pattern f` | `open f -> lines -> where ($it -> contains "pattern")` |
| `sed 's/a/b/g'` | `replace "a" "b"` |
| `jq .host conf.json` | `(open conf.json).host` |
| `cmd > f` | `cmd -> save f` |
| `cmd >> f` | `cmd -> save f --append` |
| `cmd &` then `fg` | Ctrl-Z, `bg`, `fg`, `jobs` |
| `read -s pw` | `let pw = input "password" --secret` |
| `sudo cmd` | `!sudo cmd` |

## Running a program

Any name that is not a VXS command runs the program of that name. Put `!`
in front to say it clearly: `!git status`. That is what `vxs check`
advises, so that a future VXS command with the same name would not change
the meaning of the script.

The output of a program is text; `-> lines` splits it into lines,
`-> from json` decodes it:

```text
!git log --oneline -> lines -> first 5
!docker inspect web -> from json -> first
```

## Arithmetic

```vxs
print (7 / 2)
print (7 // 2)
print (1.5mb + 512kb)
print (2h + 30min)
```

Comparing two different types is an error (`"5" == 5`): convert with
`into int`, `into float`… Only `null` compares with anything.

## What stays as in bash

- `cd`, `pwd`, `ls`, `cp`, `mv`, `rm`, `mkdir` exist;
- Ctrl-C, Ctrl-Z, history (arrows, Ctrl-R);
- `-c "code"`, scripts run with `vxs script.vxs`;
- a script without a `needs` block has all rights, as in bash;
- over ssh, commands VXS does not understand (scp, rsync, remote git) are
  relayed to `sh`.

## What VXS adds

- `needs { … }`: a script can only do what it declares;
- `--dry-run`: see what would be done;
- `vxs undo`: undo the last run;
- an audit log of every modification;
- `secret`: a password never displayed nor written to a log.

Back to the [tutorial](tutorial.md).
