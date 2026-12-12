# Bookmarks (worked example)

Build a small bookmarks service with three parts.

## 1. Function `normalize_tags`

Input: `tags` (array of strings). Output: `{ tags: string[], count: int }`.

- Trim every tag and lowercase it.
- Drop tags that are empty after trimming.
- Remove duplicates and sort the rest ascending by code point.
- If more than 5 tags remain, fail with the domain error `TOO_MANY_TAGS`.
- `count` is the number of returned tags.

## 2. CLI command `count_lines` (CLI name `count-lines`)

- Argument `path` (required string): a file inside the workspace.
- Flag `out` (optional string, default `counts.json`): where to write the result, inside the workspace.
- Read the file. If it does not exist: exit code 1, error code `FILE_NOT_FOUND`.
- A path that is absolute or contains `..` is outside the workspace: exit code 1, error code `PATH_OUTSIDE_WORKSPACE`.
- A missing `path` argument: exit code 2, error code `INVALID_ARGUMENTS`.
- Count `lines`: split the content on `"\n"`; a trailing newline does not add a line; an empty file has 0 lines.
- Count `non_empty`: the lines whose trimmed text is not empty.
- Write `{ "lines": <n>, "non_empty": <n> }` as JSON to `out`.
- On success print one JSON line `{ "output_path": <out>, "lines": <n> }` to stdout and exit with 0.

## 3. HTTP API

Store bookmarks in a SQLite table `bookmarks`.

- `POST /v1/bookmarks` with body `{ url: string (1..200 chars), title: string (1..80 chars) }` creates a bookmark and responds `201` with `{ id, url, title }`. The `id` is a server-generated UUID. An invalid body responds `400` with `{"error":{"code":"VALIDATION_ERROR","message":...}}`.
- `GET /v1/bookmarks/:id` responds `200` with `{ id, url, title }`, or `404` with error code `BOOKMARK_NOT_FOUND`.
- `GET /v1/bookmarks` responds `200` with `{ items: [{ id, url, title }] }` sorted by `title` ascending.
