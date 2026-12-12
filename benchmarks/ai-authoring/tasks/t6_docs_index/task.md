# Docs index

Build a CLI command `docs_index` (CLI name `docs-index`) that writes an `INDEX.md` listing the Markdown files of a folder.

## Inputs

- Argument `dir` (required string): a folder inside the workspace.

## Errors

- A missing `dir` argument: exit code 2, error code `INVALID_ARGUMENTS`.
- A `dir` that is absolute or contains `..` is outside the workspace: exit code 1, error code `PATH_OUTSIDE_WORKSPACE`.
- The folder does not exist: exit code 1, error code `DIR_NOT_FOUND`.

On every error nothing is written.

## Behaviour

- Find every file under `dir`, at any depth, whose name ends with `.md` (case-sensitive). Ignore all other files.
- Do not index the file `INDEX.md` that sits directly in `dir` (an `INDEX.md` in a sub-folder is an ordinary file and is indexed).
- The title of a file is the text after `# ` on the first line that starts with `# ` (the two characters `#` and a space), trimmed. That line may be anywhere in the file. If the file has no such line, the title is the file name without the `.md` ending (the name only, no folders).
- Write the file `INDEX.md` directly in `dir` (replacing it if it exists) with exactly this text:
  - first `# Index` followed by two newlines (`"# Index\n\n"`);
  - then one line per indexed file, `- [<title>](<path>)` followed by a newline, where `<path>` is the file's path relative to `dir` with `/` separators;
  - lines are sorted by `<path>` ascending in code point order (so `a.md` comes before `a/b.md`, because `.` sorts before `/`).
- With zero indexed files the whole content is `# Index\n\n`.
- Running the command twice gives the same `INDEX.md` (the old `INDEX.md` is never indexed).

On success print one JSON line `{ "count": <number of indexed files>, "output_path": "<dir>/INDEX.md" }` to stdout (with `<dir>` exactly as given) and exit with 0.
