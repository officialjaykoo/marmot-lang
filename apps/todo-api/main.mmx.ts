// Todo REST API (HTTP + SQLite).
//   GET    /todos           → 200 { items: Todo[] } (oldest first; ?done=true|false filters)
//   POST   /todos           { "title": string } → 201 Todo, location: /todos/<id>
//   PATCH  /todos/:id       { "done": boolean } → 200 Todo
//   DELETE /todos/:id       → 204
// Bad JSON or fields → 400, unknown id → 404. Run: mmx run main.mmx.ts --port 8080 --db todos.db
type Todo = { id: string; title: string; done: boolean; createdMs: int };
type View = { id: string; title: string; done: boolean };

const todos: Table<Todo> = table("todos");

function fail(status: int, code: string, message: string): HttpResponse {
  return http.json(status, json.encode({ error: { code, message } }));
}

function view(t: Todo): View {
  return { id: t.id, title: t.title, done: t.done };
}

function oldestFirst(rows: Todo[]): View[] {
  return rows
    .toSorted((a, b) => (a.createdMs !== b.createdMs ? a.createdMs - b.createdMs : str.compare(a.id, b.id)))
    .map((t) => view(t));
}

function list(db: Db, req: HttpRequest): HttpResponse {
  const done = req.query.get("done");
  if (done.kind === "none") {
    return http.json(200, json.encode({ items: oldestFirst(db.all(todos)) }));
  }
  if (done.value !== "true" && done.value !== "false") {
    return fail(400, "BAD_REQUEST", "done must be true or false");
  }
  return http.json(200, json.encode({ items: oldestFirst(db.findBy(todos, "done", done.value === "true")) }));
}

function create(db: Db, rand: Rand, clock: Clock, body: string): HttpResponse {
  const input = json.decode<{ title: string }>(body);
  if (input.kind === "err") {
    return fail(400, "BAD_REQUEST", input.error);
  }
  const title = input.value.title.trim();
  if (str.len(title) === 0 || str.len(title) > 200) {
    return fail(400, "BAD_REQUEST", "title must have 1 to 200 characters");
  }
  const saved = db.insert(todos, { id: rand.uuid(), title, done: false, createdMs: clock.nowMs() });
  if (saved.kind === "err") {
    return fail(500, "INTERNAL", "id collision");
  }
  const res = http.json(201, json.encode(view(saved.value)));
  return { ...res, headers: map.set(res.headers, "location", `/todos/${saved.value.id}`) };
}

function markDone(db: Db, id: string, body: string): HttpResponse {
  const input = json.decode<{ done: boolean }>(body);
  if (input.kind === "err") {
    return fail(400, "BAD_REQUEST", input.error);
  }
  const current = db.get(todos, id);
  if (current.kind === "none") {
    return fail(404, "NOT_FOUND", "no todo has this id");
  }
  const saved = db.update(todos, { ...current.value, done: input.value.done });
  if (saved.kind === "err") {
    return fail(404, "NOT_FOUND", "no todo has this id");
  }
  return http.json(200, json.encode(view(saved.value)));
}

function remove(db: Db, id: string): HttpResponse {
  const gone = db.delete(todos, id);
  if (gone.kind === "err") {
    return fail(404, "NOT_FOUND", "no todo has this id");
  }
  return http.empty(204);
}

export function handle(req: HttpRequest, db: Db, rand: Rand, clock: Clock, log: Log): HttpResponse {
  log.info(`${req.method} ${req.path}`);
  if (req.path === "/todos" && req.method === "GET") {
    return list(db, req);
  }
  if (req.path === "/todos" && req.method === "POST") {
    return create(db, rand, clock, req.body);
  }
  const patch = http.match(req, "PATCH", "/todos/:id");
  if (patch.kind === "some") {
    return markDone(db, patch.value.id, req.body);
  }
  const del = http.match(req, "DELETE", "/todos/:id");
  if (del.kind === "some") {
    return remove(db, del.value.id);
  }
  return fail(404, "NOT_FOUND", `no route ${req.method} ${req.path}`);
}
