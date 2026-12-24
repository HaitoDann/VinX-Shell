# VXS tutorial

Read this tutorial in order; it takes about half an hour. Type the examples
in the REPL (`vxs` with no argument): every example on this page is checked
by the project's tests.

## 1. First steps

```vxs
print "Hello"
ls .
pwd
```

`ls` does not return text but a **table**: a list of records
`{name, type, size, modified, path}`. That is the whole difference with
bash: commands exchange typed values, not lines to split.

`help` lists the commands; `help ls` details one; `help syntax` sums up the
syntax.

## 2. Values and variables

```vxs
let name = "Ana"
let age = 32
let weight = 1.5mb
let delay = 30s
print "Hello $name, you are $age"
print "In a year: $($age + 1)"
```

Every value has a type: `int`, `float`, `size` (`10kb`, `2mb`, `1kib`),
`duration` (`500ms`, `5min`, `2h`), `date`, `string`, `path`, `bool`,
`null`, list `[1, 2, 3]`, record `{name: "a", n: 1}`.

A variable is fixed; to modify it, declare it with `let mut`:

```vxs
let mut total = 0
for n in [1, 2, 3] { total = $total + $n }
print $total
```

A variable is **always a single argument**: a file name with spaces is
never split in two.

## 3. Pipelines

`->` (or `|`) passes the value to the next step. `.field` refers to a field
of the current element.

```vxs
ls . ->
    where .size > 1kb ->
    sort .size --desc ->
    select .name .size
```

In the REPL, a line ending with `->` continues on the next line. In a
script, you may also start lines with `->`.

`each` transforms each element (`$it` is the element):

```vxs
[1, 2, 3] -> each { $it * 10 }
ls . -> each { print .name }
```

Pipelines are **streams**: `first 3` stops reading as soon as three elements
are found, even on a huge file.

```vxs
range 1 1000000000 -> where $it % 7 == 0 -> first 3
```

## 4. Conditions and loops

```vxs
let n = 7
if $n > 5 { print "big" } else { print "small" }
let size = if $n > 5 { "big" } else { "small" }
for f in (ls .) { print $f.name }
let mut i = 0
while $i < 3 { i = $i + 1 }
```

A closure is a block kept in a variable: `let big = { |f| $f.size > 1mb }`, then `ls . -> where $big` or `call $big $f`.
`match` picks a case by value: `match $f.type { "file" { … } "dir" { … } else { … } }`.
`while` repeats while the condition is true; in `for` and `while`,
`break` leaves the loop and `continue` skips to the next turn.
`( … )` gives the result of a command. `$l.0` is the first element of a
list, `$l.-1` the last one.

## 5. Data: JSON, CSV, YAML…

`open` decodes according to the extension; `save` encodes.

```vxs
let c = {name: "server", port: 8080}
$c -> to json
"{\"a\": 1}" -> from json
```

In a script:

```text
open sales.csv -> where .amount > 100 -> save big.json
```

## 6. Errors

Any error stops the script, unless you handle it:

```vxs
let conf = open ./missing.json ?
let host = $conf.host ?? "localhost"
try { error "boom" } catch err { print $err.message }
```

`?` gives `null` instead of an error, `??` a default value.

## 7. Functions

```vxs
def double(n: int) { $n * 2 }
def big(limit: size = 1mb) { $in -> where .size > $limit }
print (double 21)
ls . -> big 10kb
```

A parameter with `= value` is optional; `--name` is a switch.

## 8. External programs

A name VXS does not know runs the program of that name. Put `!` in front to
be sure it is the program (and not a VXS command):

```text
!git status
!git log --oneline -> lines -> first 5
```

`-> lines` splits the output into lines, read as they come.

## 9. A real script, with its permissions

```text
# Archives photos older than a month.
needs {
    write ~/photos
    write ~/archives
}

def main(folder: path = ~/photos) {
    ls $folder
        -> where .modified < (now - 30d)
        -> each { mv .path ~/archives }
}
```

- `needs` declares what the script may do; everything else is refused, by
  VXS and by the kernel (Landlock, seccomp).
- Moving a file removes it from its folder: `mv` needs `write` on the
  source folder **and** on the destination (`write` also allows reading).
- `vxs check archive.vxs` checks the script and suggests the `needs` block.
- `vxs --dry-run archive.vxs` shows what would be done, without doing it.
- `vxs undo` undoes the last run (files go through a trash).
- Every action that modifies the system is written to the audit log.
- `vxs archive.vxs --help` shows the help generated from `main`.

## 10. Every day

- Ctrl-Z suspends a program; `jobs`, `fg`, `bg` resume it.
- `history --here`: the commands run in this folder.
- `~/.config/vxs/config.vxs`: your functions and your prompt (`def prompt()`).
- `vxs chsh` makes VXS your default shell (it tests first).

Next: [coming from bash](from-bash.md), then `help needs`, `help streams`
and `help security`.

Messages are in English or French depending on the system language;
`VXS_LANG=en` or `VXS_LANG=fr` forces it. Keywords and field names are the
same in both languages.
