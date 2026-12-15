// marmot: TS syntax, no async/Promise/npm
type Note = { id: string; title: string; body: string; version: int };

const notes: Table<Note> = table("notes");

function fail(status: int, code: string, message: string): HttpResponse {
  return http.json(status, json.encode({ error: { code, message } }));
}

function validText(title: string, body: string): boolean {
  return title.length >= 1 && title.length <= 80 && body.length <= 2000;
}

export function handle(req: HttpRequest, db: Db, rand: Rand): HttpResponse {
  if (req.method === "POST" && req.path === "/v1/notes") {
    const input = json.decode<{ title: string; body: string }>(req.body);
    if (input.kind === "err") return fail(400, "VALIDATION_ERROR", input.error);
    const { title, body } = input.value;
    if (!validText(title, body)) return fail(400, "VALIDATION_ERROR", "length out of range");
    const saved = db.insert(notes, { id: rand.uuid(), title, body, version: 1 });
    if (saved.kind === "err") return fail(500, "INTERNAL", "id collision");
    return http.json(201, json.encode(saved.value));
  }
  if (req.method === "GET" && req.path === "/v1/notes") {
    const q = req.query.get("q") ?? "";
    const items = db
      .all(notes)
      .filter((n) => n.title.includes(q))
      .toSorted((a, b) => {
        const c = str.compare(a.title, b.title);
        return c !== 0 ? c : str.compare(a.id, b.id);
      })
      .map((n) => ({ id: n.id, title: n.title, version: n.version }));
    return http.json(200, json.encode({ items }));
  }
  const one = http.match(req, "GET", "/v1/notes/:id");
  if (one !== undefined) {
    const note = db.get(notes, one.id);
    if (note === undefined) return fail(404, "NOTE_NOT_FOUND", "no note has this id");
    return http.json(200, json.encode(note));
  }
  const patch = http.match(req, "PATCH", "/v1/notes/:id");
  if (patch !== undefined) {
    const input = json.decode<{ title: string; body: string; expected_version: int }>(req.body);
    if (input.kind === "err") return fail(400, "VALIDATION_ERROR", input.error);
    const { title, body, expected_version } = input.value;
    if (!validText(title, body)) return fail(400, "VALIDATION_ERROR", "length out of range");
    const current = db.get(notes, patch.id);
    if (current === undefined) return fail(404, "NOTE_NOT_FOUND", "no note has this id");
    if (current.version !== expected_version) {
      return fail(409, "VERSION_CONFLICT", "the note was changed by someone else");
    }
    const saved = db.update(notes, { id: current.id, title, body, version: current.version + 1 });
    if (saved.kind === "err") return fail(404, "NOTE_NOT_FOUND", "no note has this id");
    return http.json(200, json.encode(saved.value));
  }
  return fail(404, "NOT_FOUND", "no such route");
}
