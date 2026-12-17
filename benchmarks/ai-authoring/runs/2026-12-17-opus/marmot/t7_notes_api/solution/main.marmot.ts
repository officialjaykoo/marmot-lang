// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts.

interface Note {
  id: string;
  title: string;
  body: string;
  version: int;
}

interface NoteItem {
  id: string;
  title: string;
  version: int;
}

interface NoteInput {
  title: string;
  body: string;
}

export function errorBody(code: string, message: string): string {
  return json.toString({ error: { code: code, message: message } });
}

export function charCount(s: string): int {
  return str.charCount(s);
}

export function compareCodePoints(a: string, b: string): int {
  const ca = str.chars(a);
  const cb = str.chars(b);
  const n: int = ca.length < cb.length ? ca.length : cb.length;
  for (let i = 0; i < n; i++) {
    const x = ca[i].codePointAt(0) ?? 0;
    const y = cb[i].codePointAt(0) ?? 0;
    if (x !== y) {
      return x < y ? -1 : 1;
    }
  }
  if (ca.length === cb.length) {
    return 0;
  }
  return ca.length < cb.length ? -1 : 1;
}

export function compareItems(a: Note, b: Note): int {
  const c = compareCodePoints(a.title, b.title);
  if (c !== 0) {
    return c;
  }
  return compareCodePoints(a.id, b.id);
}

export function validateInput(raw: string): Result<NoteInput, "VALIDATION_ERROR"> {
  const parsed = json.fromStr(raw);
  if (parsed.kind !== "ok") {
    return err("VALIDATION_ERROR");
  }
  const obj = json.asObject(parsed.value);
  if (obj === undefined) {
    return err("VALIDATION_ERROR");
  }
  const t = obj.get("title");
  const b = obj.get("body");
  if (t === undefined || b === undefined) {
    return err("VALIDATION_ERROR");
  }
  const title = json.asStr(t);
  const body = json.asStr(b);
  if (title === undefined || body === undefined) {
    return err("VALIDATION_ERROR");
  }
  if (charCount(title) < 1 || charCount(title) > 80 || charCount(body) > 2000) {
    return err("VALIDATION_ERROR");
  }
  return ok({ title: title, body: body });
}

export function parseExpectedVersion(raw: string): Result<int, "VALIDATION_ERROR"> {
  const parsed = json.fromStr(raw);
  if (parsed.kind !== "ok") {
    return err("VALIDATION_ERROR");
  }
  const obj = json.asObject(parsed.value);
  if (obj === undefined) {
    return err("VALIDATION_ERROR");
  }
  const v = obj.get("expected_version");
  if (v === undefined) {
    return err("VALIDATION_ERROR");
  }
  const f = json.asF64(v);
  if (f === undefined || !Number.isInteger(f)) {
    return err("VALIDATION_ERROR");
  }
  const i = floatToInt(f);
  if (i === undefined) {
    return err("VALIDATION_ERROR");
  }
  return ok(i);
}

function fail(status: int, code: string, message: string): HttpResponse {
  return http.json(status, json.encode({ error: { code: code, message: message } }));
}

function noteJson(n: Note): Json {
  return json.encode({ id: n.id, title: n.title, body: n.body, version: n.version });
}

export function handle(req: HttpRequest, db: Db, rand: Rand, clock: Clock): HttpResponse {
  const notes: Table<Note> = table("notes");

  if (http.match(req, "POST", "/v1/notes") !== undefined) {
    const input = validateInput(req.body);
    if (input.kind !== "ok") {
      return fail(400, "VALIDATION_ERROR", "title must be 1-80 characters and body 0-2000 characters");
    }
    const note: Note = { id: rand.uuidV7(clock), title: input.value.title, body: input.value.body, version: 1 };
    const saved = db.insert(notes, note);
    if (saved.kind !== "ok") {
      return fail(500, "INTERNAL_ERROR", "could not save the note");
    }
    return http.json(201, noteJson(note));
  }

  if (http.match(req, "GET", "/v1/notes") !== undefined) {
    const q = req.query.get("q");
    const items: Note[] = [];
    for (const n of db.all(notes)) {
      if (q === undefined || n.title.includes(q)) {
        items.push(n);
      }
    }
    items.sort(compareItems);
    const out: NoteItem[] = [];
    for (const n of items) {
      out.push({ id: n.id, title: n.title, version: n.version });
    }
    return http.json(200, json.encode({ items: out }));
  }

  const getM = http.match(req, "GET", "/v1/notes/:id");
  if (getM !== undefined) {
    const found = db.get(notes, getM.id);
    if (found === undefined) {
      return fail(404, "NOTE_NOT_FOUND", "no note has this id");
    }
    return http.json(200, noteJson(found));
  }

  const patchM = http.match(req, "PATCH", "/v1/notes/:id");
  if (patchM !== undefined) {
    const input = validateInput(req.body);
    const ev = parseExpectedVersion(req.body);
    if (input.kind !== "ok" || ev.kind !== "ok") {
      return fail(400, "VALIDATION_ERROR", "title, body or expected_version is invalid");
    }
    const found = db.get(notes, patchM.id);
    if (found === undefined) {
      return fail(404, "NOTE_NOT_FOUND", "no note has this id");
    }
    if (found.version !== ev.value) {
      return fail(409, "VERSION_CONFLICT", `expected version ${ev.value} but the note has version ${found.version}`);
    }
    const updated: Note = { id: found.id, title: input.value.title, body: input.value.body, version: found.version + 1 };
    const saved = db.update(notes, updated);
    if (saved.kind !== "ok") {
      return fail(500, "INTERNAL_ERROR", "could not save the note");
    }
    return http.json(200, noteJson(updated));
  }

  return fail(404, "NOT_FOUND", "no such route");
}
