// t7 notes_api (HTTP + DB): create, read, list and optimistic update of notes.
type Note = { id: string; title: string; body: string; version: int };
type Input = { title: string; body: string };

const notes: Table<Note> = table("notes");

function fail(status: int, code: string, message: string): HttpResponse {
  return { status, body: json.encode({ error: { code, message } }) };
}

function textBetween(v: Option<Json>, min: int, max: int): Option<string> {
  if (v.kind === "none") return none();
  const j = v.value;
  if (j.kind !== "string") return none();
  const n = str.len(j.value);
  if (n < min || n > max) return none();
  return some(j.value);
}

function parseInput(doc: Json): Option<Input> {
  const title = textBetween(json.get(doc, "title"), 1, 80);
  const body = textBetween(json.get(doc, "body"), 0, 2000);
  if (title.kind === "none" || body.kind === "none") return none();
  return some({ title: title.value, body: body.value });
}

function parseVersion(doc: Json): Option<int> {
  const v = json.get(doc, "expected_version");
  if (v.kind === "none") return none();
  const j = v.value;
  if (j.kind !== "number") return none();
  return floatToInt(j.value);
}

function create(db: Db, rand: Rand, body: string): HttpResponse {
  const parsed = json.parse(body);
  if (parsed.kind === "err") return fail(400, "VALIDATION_ERROR", "body is not JSON");
  const input = parseInput(parsed.value);
  if (input.kind === "none") return fail(400, "VALIDATION_ERROR", "title or body is invalid");
  const note: Note = {
    id: rand.uuid(),
    title: input.value.title,
    body: input.value.body,
    version: 1,
  };
  const saved = db.insert(notes, note);
  if (saved.kind === "err") return fail(409, "CONFLICT", "id already exists");
  return { status: 201, body: json.encode(saved.value) };
}

function getOne(db: Db, id: string): HttpResponse {
  const found = db.get(notes, id);
  if (found.kind === "none") return fail(404, "NOTE_NOT_FOUND", "no note has this id");
  return { status: 200, body: json.encode(found.value) };
}

function list(db: Db, query: Map<string, string>): HttpResponse {
  const q = query.get("q");
  const all = db.all(notes);
  const matching = q.kind === "some" ? all.filter((n) => n.title.includes(q.value)) : all;
  const items = matching
    .toSorted((a, b) => {
      const byTitle = str.compare(a.title, b.title);
      return byTitle !== 0 ? byTitle : str.compare(a.id, b.id);
    })
    .map((n) => ({ id: n.id, title: n.title, version: n.version }));
  return { status: 200, body: json.encode({ items }) };
}

function update(db: Db, id: string, body: string): HttpResponse {
  const parsed = json.parse(body);
  if (parsed.kind === "err") return fail(400, "VALIDATION_ERROR", "body is not JSON");
  const input = parseInput(parsed.value);
  const expected = parseVersion(parsed.value);
  if (input.kind === "none" || expected.kind === "none")
    return fail(400, "VALIDATION_ERROR", "invalid body");
  const current = db.get(notes, id);
  if (current.kind === "none") return fail(404, "NOTE_NOT_FOUND", "no note has this id");
  if (current.value.version !== expected.value)
    return fail(409, "VERSION_CONFLICT", "the note has changed");
  const next: Note = {
    ...current.value,
    title: input.value.title,
    body: input.value.body,
    version: current.value.version + 1,
  };
  const saved = db.update(notes, next);
  if (saved.kind === "err") return fail(404, "NOTE_NOT_FOUND", "no note has this id");
  return { status: 200, body: json.encode(saved.value) };
}

export function handle(req: HttpRequest, db: Db, rand: Rand): HttpResponse {
  if (req.method === "POST" && req.path === "/v1/notes") return create(db, rand, req.body);
  if (req.method === "GET" && req.path === "/v1/notes") return list(db, req.query);
  const one = http.match(req, "GET", "/v1/notes/:id");
  if (one.kind === "some") return getOne(db, unwrapOr(one.value.get("id"), ""));
  const patch = http.match(req, "PATCH", "/v1/notes/:id");
  if (patch.kind === "some") return update(db, unwrapOr(patch.value.get("id"), ""), req.body);
  return fail(404, "NOT_FOUND", "no such route");
}
