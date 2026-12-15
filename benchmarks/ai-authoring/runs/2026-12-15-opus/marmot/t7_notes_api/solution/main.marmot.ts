// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts. Receipt of the last verified build: VERIFIED.md.

export type Note = { id: string; title: string; body: string; version: int };
export type NoteSummary = { id: string; title: string; version: int };
export type NoteInput = { title: string; body: string };
export type PatchInput = { title: string; body: string; expectedVersion: int };

export function errorResponse(status: int, code: string, message: string): HttpResponse {
  return http.json(status, json.encode({ error: { code: code, message: message } }));
}

function getString(fields: Map<string, Json>, key: string): string | undefined {
  const v = fields.get(key);
  if (v === undefined) {
    return undefined;
  }
  if (v.kind === "string") {
    return v.value;
  }
  return undefined;
}

function parseObject(text: string): Map<string, Json> | undefined {
  const parsed = json.parse(text);
  if (parsed.kind === "err") {
    return undefined;
  }
  const v = parsed.value;
  if (v.kind === "object") {
    return v.fields;
  }
  return undefined;
}

function validTitleBody(title: string, body: string): boolean {
  const tl = str.len(title);
  const bl = str.len(body);
  return tl >= 1 && tl <= 80 && bl <= 2000;
}

export function parseNoteInput(text: string): NoteInput | undefined {
  const fields = parseObject(text);
  if (fields === undefined) {
    return undefined;
  }
  const title = getString(fields, "title");
  const body = getString(fields, "body");
  if (title === undefined || body === undefined) {
    return undefined;
  }
  if (!validTitleBody(title, body)) {
    return undefined;
  }
  return { title: title, body: body };
}

export function parsePatchInput(text: string): PatchInput | undefined {
  const fields = parseObject(text);
  if (fields === undefined) {
    return undefined;
  }
  const base = parseNoteInput(text);
  if (base === undefined) {
    return undefined;
  }
  const ev = fields.get("expected_version");
  if (ev === undefined) {
    return undefined;
  }
  if (ev.kind !== "number") {
    return undefined;
  }
  if (!Number.isInteger(ev.value)) {
    return undefined;
  }
  const n = floatToInt(ev.value);
  if (n === undefined) {
    return undefined;
  }
  return { title: base.title, body: base.body, expectedVersion: n };
}

// Compare two strings by Unicode code point order.
export function compareCodePoints(a: string, b: string): int {
  const ca = str.chars(a);
  const cb = str.chars(b);
  const n = Math.min(ca.length, cb.length);
  for (let i = 0; i < n; i++) {
    const x = (ca[i] ?? "").codePointAt(0) ?? 0;
    const y = (cb[i] ?? "").codePointAt(0) ?? 0;
    if (x < y) {
      return -1;
    }
    if (x > y) {
      return 1;
    }
  }
  if (ca.length < cb.length) {
    return -1;
  }
  if (ca.length > cb.length) {
    return 1;
  }
  return 0;
}

export function listItems(all: Note[], q: string | undefined): NoteSummary[] {
  const filtered = q === undefined ? all : all.filter((n) => n.title.includes(q));
  const sorted = filtered.toSorted((a, b) => {
    const c = compareCodePoints(a.title, b.title);
    if (c !== 0) {
      return c;
    }
    return compareCodePoints(a.id, b.id);
  });
  return sorted.map((n) => ({ id: n.id, title: n.title, version: n.version }));
}

function notFound(): HttpResponse {
  return errorResponse(404, "NOTE_NOT_FOUND", "note not found");
}

function invalid(): HttpResponse {
  return errorResponse(400, "VALIDATION_ERROR", "invalid request body");
}

export function handle(req: HttpRequest, db: Db, rand: Rand): HttpResponse {
  const notes: Table<Note> = table("notes");

  if (http.match(req, "POST", "/v1/notes") !== undefined) {
    const input = parseNoteInput(req.body);
    if (input === undefined) {
      return invalid();
    }
    const note: Note = { id: rand.uuid(), title: input.title, body: input.body, version: 1 };
    const r = db.insert(notes, note);
    if (r.kind === "err") {
      return errorResponse(500, "INTERNAL_ERROR", "could not store note");
    }
    return http.json(201, json.encode(note));
  }

  if (http.match(req, "GET", "/v1/notes") !== undefined) {
    const items = listItems(db.all(notes), req.query.get("q"));
    return http.json(200, json.encode({ items: items }));
  }

  const g = http.match(req, "GET", "/v1/notes/:id");
  if (g !== undefined) {
    const note = db.get(notes, g.id);
    if (note === undefined) {
      return notFound();
    }
    return http.json(200, json.encode(note));
  }

  const p = http.match(req, "PATCH", "/v1/notes/:id");
  if (p !== undefined) {
    const input = parsePatchInput(req.body);
    if (input === undefined) {
      return invalid();
    }
    const note = db.get(notes, p.id);
    if (note === undefined) {
      return notFound();
    }
    if (note.version !== input.expectedVersion) {
      return errorResponse(409, "VERSION_CONFLICT", "version conflict");
    }
    const updated: Note = { id: note.id, title: input.title, body: input.body, version: note.version + 1 };
    const r = db.update(notes, updated);
    if (r.kind === "err") {
      return notFound();
    }
    return http.json(200, json.encode(updated));
  }

  return errorResponse(404, "NOT_FOUND", "route not found");
}
