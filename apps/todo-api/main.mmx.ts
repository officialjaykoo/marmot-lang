// Todo REST API (HTTP + SQLite).
//   GET    /todos           → 200 { items: Todo[] } (oldest first)
//   POST   /todos           { "title": string } → 201 Todo
//   PATCH  /todos/:id       { "done": boolean } → 200 Todo
//   DELETE /todos/:id       → 200 { deleted: id }
// Bad JSON or fields → 400, unknown id → 404. Run: mmx run main.mmx.ts --port 8080 --db todos.db
type Todo = { id: string; title: string; done: boolean; createdMs: int; deleted: boolean };
type View = { id: string; title: string; done: boolean };

const todos: Table<Todo> = table("todos");

function fail(status: int, code: string, message: string): HttpResponse {
  return { status, body: json.encode({ error: { code, message } }) };
}

function view(t: Todo): View {
  return { id: t.id, title: t.title, done: t.done };
}

function field(body: string, name: string): Result<Json, string> {
  const parsed = json.parse(body);
  if (parsed.kind === "err") {
    return err("body is not JSON");
  }
  const v = json.get(parsed.value, name);
  if (v.kind === "none") {
    return err(`missing field ${name}`);
  }
  return ok(v.value);
}

function list(db: Db): HttpResponse {
  const items = db
    .all(todos)
    .filter((t) => !t.deleted)
    .toSorted((a, b) => (a.createdMs !== b.createdMs ? a.createdMs - b.createdMs : str.compare(a.id, b.id)))
    .map((t) => view(t));
  return { status: 200, body: json.encode({ items }) };
}

function create(db: Db, rand: Rand, clock: Clock, body: string): HttpResponse {
  const f = field(body, "title");
  if (f.kind === "err") {
    return fail(400, "BAD_REQUEST", f.error);
  }
  const j = f.value;
  if (j.kind !== "string") {
    return fail(400, "BAD_REQUEST", "title must be a string");
  }
  const title = j.value.trim();
  if (title.length === 0 || title.length > 200) {
    return fail(400, "BAD_REQUEST", "title must have 1 to 200 characters");
  }
  const todo: Todo = { id: rand.uuid(), title, done: false, createdMs: clock.nowMs(), deleted: false };
  const saved = db.insert(todos, todo);
  if (saved.kind === "err") {
    return fail(500, "INTERNAL", "id collision");
  }
  return { status: 201, body: json.encode(view(saved.value)) };
}

function live(db: Db, id: string): Option<Todo> {
  const found = db.get(todos, id);
  if (found.kind === "some" && !found.value.deleted) {
    return found;
  }
  return none();
}

function markDone(db: Db, id: string, body: string): HttpResponse {
  const f = field(body, "done");
  if (f.kind === "err") {
    return fail(400, "BAD_REQUEST", f.error);
  }
  const j = f.value;
  if (j.kind !== "bool") {
    return fail(400, "BAD_REQUEST", "done must be true or false");
  }
  const current = live(db, id);
  if (current.kind === "none") {
    return fail(404, "NOT_FOUND", "no todo has this id");
  }
  const saved = db.update(todos, { ...current.value, done: j.value });
  if (saved.kind === "err") {
    return fail(404, "NOT_FOUND", "no todo has this id");
  }
  return { status: 200, body: json.encode(view(saved.value)) };
}

function remove(db: Db, id: string): HttpResponse {
  const current = live(db, id);
  if (current.kind === "none") {
    return fail(404, "NOT_FOUND", "no todo has this id");
  }
  const saved = db.update(todos, { ...current.value, deleted: true });
  if (saved.kind === "err") {
    return fail(404, "NOT_FOUND", "no todo has this id");
  }
  return { status: 200, body: json.encode({ deleted: id }) };
}

export function handle(req: HttpRequest, db: Db, rand: Rand, clock: Clock): HttpResponse {
  if (req.path === "/todos" && req.method === "GET") {
    return list(db);
  }
  if (req.path === "/todos" && req.method === "POST") {
    return create(db, rand, clock, req.body);
  }
  const patch = http.match(req, "PATCH", "/todos/:id");
  if (patch.kind === "some") {
    return markDone(db, unwrapOr(patch.value.get("id"), ""), req.body);
  }
  const del = http.match(req, "DELETE", "/todos/:id");
  if (del.kind === "some") {
    return remove(db, unwrapOr(del.value.get("id"), ""));
  }
  return fail(404, "NOT_FOUND", `no route ${req.method} ${req.path}`);
}
