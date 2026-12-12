# Notes API

Build a small notes service as an HTTP API. Store notes in a SQLite table `notes`.

A note is `{ id, title, body, version }`:

- `id`: string, a server-generated UUID.
- `title`: string, 1 to 80 characters.
- `body`: string, 0 to 2000 characters (may be empty).
- `version`: integer, 1 for a new note, increased by 1 on every successful update.

All errors are JSON `{"error":{"code":"...","message":"..."}}`.

## Endpoints

### `POST /v1/notes`

Body `{ title, body }`. Creates a note with `version` 1 and responds `201` with the full note `{ id, title, body, version }`. An invalid body (missing or wrongly typed field, or a length out of range) responds `400` with error code `VALIDATION_ERROR`.

### `GET /v1/notes/:id`

Responds `200` with the note, or `404` with error code `NOTE_NOT_FOUND` when no note has that id.

### `PATCH /v1/notes/:id`

Body `{ title, body, expected_version }` where `title` and `body` follow the same rules as on create and `expected_version` is an integer. This is an optimistic update:

- an invalid body responds `400` with error code `VALIDATION_ERROR`;
- if no note has that id, respond `404` with error code `NOTE_NOT_FOUND`;
- if `expected_version` differs from the note's current `version`, respond `409` with error code `VERSION_CONFLICT` and change nothing;
- otherwise replace `title` and `body`, increase `version` by 1, and respond `200` with the updated note `{ id, title, body, version }`.

### `GET /v1/notes`

Optional query parameter `q`. Responds `200` with `{ items: [ { id, title, version } ] }` (no `body`):

- with `q`, only notes whose `title` contains `q` as a case-sensitive substring; without `q`, all notes;
- sorted by `title` ascending in code point order; notes with the same title are ordered by `id` ascending.
