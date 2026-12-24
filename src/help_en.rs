//! English help: command descriptions and topics (same order and names as
//! `help.rs`; usages and examples are shared).

/// (command, description)
pub const DESC: &[(&str, &str)] = &[
    ("each", "Runs the block for each element ($it, or the chosen name); returns the list of results. With --parallel, n elements are processed at the same time (default: one per core); output and results stay in order, the first error stops everything, and outer variables cannot be modified."),
    ("print", "Prints its arguments separated by a space; without arguments, prints the pipeline input. --err writes to standard error (like echo … >&2)."),
    ("ls", "Lists a folder: a list of records {name, type, size, modified, path}; modified is a date (local time). --all includes hidden files; --recursive walks subfolders (name becomes the relative path, links are not followed). A pattern (`*.jpg`, `report-?.txt`) filters the folder; a file gives its own row."),
    ("history", "The structured REPL history: a list of {date, command, dir, duration, status} (status 0 = success). n: the last n; --here: those run in this folder; --failed: those that failed. Secrets are masked."),
    ("jobs", "REPL jobs suspended with Ctrl-Z or left in the background: a list of {id, state, command, pid}. Linux only (the Windows console cannot suspend a program)."),
    ("fg", "Brings job n (the last one by default) back to the foreground: VXS waits for it to finish, Ctrl-Z suspends it again."),
    ("bg", "Job n (the last one by default) keeps running in the background; VXS reports its end before the next prompt."),
    ("clear", "Clears the screen (cls does the same)."),
    ("cls", "Clears the screen (like clear)."),
    ("now", "The current date and time. With a duration: now - 7d (a week ago)."),
    ("sleep", "Waits for the given duration (ms, s, min, h, d)."),
    ("cd", "Changes the current folder (without argument: home folder)."),
    ("pwd", "Returns the current folder."),
    ("where", "Keeps the elements for which the condition is true. .field refers to a field of the element."),
    ("sort", "Sorts a list, optionally by a field."),
    ("select", "Keeps only some fields."),
    ("first", "First element, or the first n. On a stream, reading stops as soon as enough is read."),
    ("length", "Number of elements of a list (or characters of a text)."),
    ("lines", "Splits a text into a list of lines. Right after `open file` or an external program, lines are read as they come (stream, constant memory)."),
    ("trim", "Removes spaces (or the given characters) at the start and the end."),
    ("describe", "Gives the type of a value."),
    ("mkdir", "Creates folders. Needs write. Logged."),
    ("rm", "Deletes. A folder needs --recursive; / and the home folder are forbidden. Needs write. Logged."),
    ("cp", "Copies. Overwrites nothing without --force. Needs read (source) and write (destination). Logged."),
    ("mv", "Moves or renames. Needs write on both. Logged."),
    ("save", "Writes the input to a file. Text is written as is; a value is encoded by extension (.json, .csv, .yaml, .toml). Needs write. Logged."),
    ("open", "Reads a file: .json, .csv, .tsv, .toml, .yaml/.yml are decoded, the rest gives text (--raw: always text). Needs read."),
    ("from", "Decodes text in this format."),
    ("to", "Encodes a value in this format. --compact: JSON on a single line. Dates are written in ISO 8601 (2026-12-24T09:00:00+01:00)."),
    ("error", "Raises an error (catchable with try)."),
    ("exit", "Ends the script (code 0 to 255)."),
    ("sandbox", "State of the confinement of external programs (Landlock on Linux)."),
    ("help", "This help."),
    ("split", "Splits a text into a list. Without separator: on spaces."),
    ("join", "Joins a list into a text."),
    ("replace", "Replaces all occurrences. With --regex, $1 refers to a group."),
    ("upper", "Converts to upper case (text or list of texts)."),
    ("lower", "Converts to lower case (text or list of texts)."),
    ("contains", "True if the text contains this piece, or the list contains this value."),
    ("starts-with", "True if the text starts this way."),
    ("ends-with", "True if the text ends this way."),
    ("matches", "True if the text matches the regular expression."),
    ("parse", "Splits each line with named groups: one record per line (null when the line does not match). Fields are text: convert with into int."),
    ("find", "All matches (or the first group ( ) of each)."),
    ("sum", "Sum of numbers, sizes or durations."),
    ("avg", "Average."),
    ("min", "Smallest value."),
    ("max", "Largest value."),
    ("prompt-info", "Prompt information: {user, host, dir, git, status, duration, root}. To write your own prompt() function in config.vxs."),
    ("exists", "True if the file or folder exists. Needs read."),
    ("disk", "Space of the disk holding the path: {total, free, used, percent}."),
    ("range", "Integers from start to end included, produced on demand (stream): range 1 1000000000 -> first 3 is immediate."),
    ("round", "Rounds a number."),
    ("lock", "One run at a time: the lock is held until the script ends (released even if VXS is killed). A second run stops with an error. For cron and systemd."),
    ("setenv", "Sets an environment variable for the programs run afterwards (like export NAME=value in bash). A script with needs must declare env NAME; PATH, LD_* and DYLD_* cannot change in a confined script."),
    ("call", "Calls a closure { |x| … }; the pipeline input is the first argument."),
    ("wasm", "Calls a function of a WebAssembly module, in a sandbox: the module can only compute on numbers (no files, network or programs). Needs read on the file."),
    ("sqrt", "Square root."),
    ("pow", "Power."),
    ("median", "Middle value (median)."),
    ("zip", "Pairs two lists element by element."),
    ("chunk", "Splits a list into chunks."),
    ("flatten", "Flattens a list of lists by one level."),
    ("http", "Web request. The site must be allowed (`web site.com` in needs). JSON is decoded; a 4xx/5xx code is an error, except with --full which returns {status, headers, body}."),
    ("sqlite", "Queries an SQLite database. The ? receive the values (no injection possible). A SELECT returns a table; a modification returns {changes} and is logged."),
    ("archive", "Creates, lists or extracts .zip, .tar, .tar.gz archives. Nothing is written outside the extraction folder; links are refused."),
    ("secret", "Creates a secret value (password, token). It is never displayed, nor written to the audit log or a file (******). A text built with a secret (\"Bearer $token\") is a secret. External programs and http receive the real text. --env reads an environment variable (allowed by needs), --ask asks for it on the keyboard without showing it."),
    ("reveal", "The text of a secret, for a command that expects text. It stays masked in what VXS displays and logs."),
    ("input", "Asks a question and returns the answer (masked with --secret)."),
    ("confirm", "Asks yes/no (no by default). Returns a boolean."),
    ("choose", "Shows a numbered menu and returns the chosen element."),
    ("reverse", "Reverses a list (or a text)."),
    ("uniq", "Removes duplicates, keeping the first. --count counts each value: a list of {value, count} (like sort | uniq -c)."),
    ("last", "Last element, or the last n."),
    ("skip", "Skips the first n elements (1 by default)."),
    ("group-by", "Groups by field value (or by value, without a field): a list of {group, count, items}."),
    ("date", "Reads a date: 2026-03-01, 2026-03-01 14:30, 2026-03-01T14:30:00Z."),
    ("format-date", "Writes a date: %d day, %m month, %Y year, %H hour, %M minute, %A weekday."),
    ("into", "Explicit conversion: int, float, string, size, duration, date."),
];

/// (French topic name, English name, text)
pub const TOPICS: &[(&str, &str, &str)] = &[
    (
        "modules",
        "modules",
        "\
Modules and distribution
  use ./lib/tools.vxs      a file of the project
  use weather              an installed module (vxs_modules/weather/)

  vxs add https://github.com/ana/vxs-weather@v1.2
      downloads, shows the rights the module will use, asks for
      confirmation, installs and pins the commit in vxs.lock
  vxs install              reinstalls exactly vxs.lock (refuses different content)
  vxs modules              lists, and reports a modified module
  vxs remove weather

  vxs build script.vxs -o tool
      a single executable: vxs, the script and its modules; runs without VXS
  vxs convert script.sh -o script.vxs
      translates bash; \"# TO TRANSLATE\" and \"# DANGER\" mark the rest

Splitting code into files
  use ./tools.vxs             loads the defs of the file (path relative to the script)
A module only contains defs (and uses); it does not declare needs.
Entry point of a script:
  # Tidies a folder.                this comment becomes the help
  def main(folder: path = ., --force, --max: int = 5) { … }
VXS calls main with the arguments and generates the help: vxs tidy.vxs --help",
    ),
    (
        "undo",
        "undo",
        "\
Undoing the last run: vxs undo
  rm, mv, cp --force and save go through a trash specific to each
  run (a script, vxs -c, or a REPL line).
  vxs undo              puts everything back as before the last run
  vxs undo --dry-run    shows what would be done
  vxs undo --list       lists the kept runs
  Nothing is overwritten: a file recreated or modified since is kept.
  Settings: VXS_TRASH_DAYS (7 days), VXS_TRASH_MAX (1gb; a bigger
  element is deleted permanently, with a warning), VXS_TRASH_RUNS
  (50 runs), VXS_TRASH_DIR, and VXS_UNDO=0 to disable.",
    ),
    (
        "flux",
        "streams",
        "\
Streaming pipelines
  Elements flow one by one: constant memory, early stop.
  open big.log -> lines -> where ($it -> contains \"ERR\") -> first 10
  range 1 10000000000 -> where $it % 7 == 0 -> first 3
  !journalctl -f -> lines -> where ($it -> contains \"sshd\")
  for l in (open sales.csv -> where .amount > 100) { print $l.client }

  Produce a stream : range, ls --recursive, open x.csv/.tsv,
                     open file -> lines, !program -> lines
  Read a stream    : where, each, first, length, sum, for
  Need everything  : sort, group-by, reverse… (they receive the list)

  each / where / for blocks made of expressions, let and if are
  compiled to bytecode: several times faster, same result.
  VXS_VM=0 interprets them.",
    ),
    (
        "syntaxe",
        "syntax",
        "\
VXS basics
  ls ~/docs                     a command and its arguments
  let name = \"Ana\"              create a variable (let mut to modify it)
  print \"Hello $name\"           insert a variable in a text (${name}.txt to stick)
  ls . -> where .size > 1mb     -> passes a typed value to the next step (| too)
  ls . -> each { print .name }  each: for each element ($it, or each f { … })
  if $x > 3 { … } else { … }    conditions
  for f in (ls .) { … }         loops; ( … ) gives the result of a command
  let big = { |f| $f.size > 1mb }    closure: ls . -> where $big, call $big $f
  match $t { \"a\", \"b\" { … } else { … } }  picks a case by value
  while $n < 10 { … }           while loop; break leaves the loop, continue skips to the next turn
  # comment
A pipeline can continue on the next line starting with ->.
.field: field of the current element (in where, each, sort, select).
Operators are surrounded by spaces: $x > 3. !name forces an external program (^name too).
  \"Total: $($n * 2)\"            a computation in a text
  let t = if $a { 1 } else { 2 }  if gives a value
  $l.0  $l.-1  $c.port?         element by position, last; ?: null if missing
  7 / 2 = 3.5   7 // 2 = 3      exact division, integer division
Comparing two different types (\"5\" == 5) is an error, except with null.
Types: int (42), float (1.5), size (10kb, 2mb, 1kib), duration (500ms, 30s, 5min, 2h, 7d),
date (now, now - 7d), string, path (~/a, ./b, /c), bool, null, list ([1, 2]),
record ({name: \"a\", n: 1}).",
    ),
    (
        "needs",
        "needs",
        "\
Permissions of a script (optional, at the top of the script)
  needs {
      read    ~/docs, ~/photos      read under these paths
      write   ~/backup              read and write under this path
      run     git, gzip             allowed external programs (* = all)
      net                           open network (closed otherwise)
      web     api.github.com        web access to this site only (http)
      env     EDITOR                environment variables passed besides the minimum
      time    5min                  maximum duration of the script
      memory  512mb                 maximum memory of an external program (Linux and Windows)
  }
  needs all                         all rights, said explicitly
Without needs, a script has all rights, like in bash (everything is logged).
With needs, it has ONLY what is declared, checked by VXS and by the kernel (Landlock).
Strict mode (VXS_STRICT=1): scripts without needs are refused.
`vxs check script.vxs` suggests the right needs block. The old line `needs: …` is still accepted.",
    ),
    (
        "erreurs",
        "errors",
        "\
Error handling: any error stops the script, except:
  let c = open ./conf.json ?          ?: null instead of an error
  let h = $c.host ?? \"localhost\"      ??: default value if null or error
  try { … } catch err { print $err.message }
exit, Ctrl-C and the `time` limit are never caught.",
    ),
    (
        "fonctions",
        "functions",
        "\
Functions
  def size_of(folder: path) {
      ls $folder -> sum .size     the last value is returned (or return)
  }
  def big(limit: size = 1mb) { $in -> where .size > $limit }    $in: pipeline input
  def copy(src: path, dst: path, --force, --max: int = 10) { … }
  print (size_of ~/docs)
  ls . -> big                limit takes its default value
  copy ./a ./b --force --max 3
Parameter = value: optional. --name: switch (true if given).
--name: type = value: option with a value.
A function only sees its parameters, $in, $env, $args and $vxs ({version, os, dry_run, script_dir}), $script_dir.
Calling a function: `my-function a b`, or `(my-function a b)` in an expression.
Types: any, bool, int, float, size, duration, date, string, path, list, record, nothing.",
    ),
    (
        "securite",
        "security",
        "\
What VXS protects
  - typed values: a variable is always ONE argument, never re-split;
  - programs launched without an intermediate shell;
  - needs checked by VXS and by the kernel: Landlock + seccomp on Linux
    (without `net`, neither TCP nor UDP), Job Object on Windows;
  - vxs undo: rm, mv, cp --force and save can be undone (help undo);
  - secret: a value never displayed nor logged (help secret);
  - minimal environment passed to the programs of a script;
  - --dry-run and audit log for each action that modifies the system;
  - vxs trust: refuses a script modified since it was approved.",
    ),
    (
        "outils",
        "tools",
        "\
Tools
  vxs check script.vxs     checks without running and suggests the needs block
  vxs ide script.vxs       editor and console (F5 run, F6 simulate, F2 console)
  vxs trust script.vxs     approves a script; --require-trust only runs those
  ~/.config/vxs/config.vxs run when the REPL starts; def prompt() { … } changes the prompt
  Ctrl-C                   interrupts the current command
  Ctrl-Z, jobs, fg, bg     suspend and resume programs (Linux)",
    ),
];
