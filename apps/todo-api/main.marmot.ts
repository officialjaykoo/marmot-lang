// Todo REST API (HTTP + SQLite).
//   GET    /todos           → 200 { items: Todo[] } (oldest first; ?done=true|false filters)
//   POST   /todos           { "title": string } → 201 Todo, location: /todos/<id>
//   PATCH  /todos/:id       { "done": boolean } → 200 Todo
//   DELETE /todos/:id       → 204
// Bad JSON or fields → 400, unknown id → 404. Run: marmot run main.marmot.ts --port 8080 --db todos.db
// Windows: `curl -d '{"title":"우유"}'` in Git Bash or cmd may send the text in the console's
// code page, not UTF-8, and gets 400. Send a UTF-8 file instead:
//   curl --data-binary @body.json http://127.0.0.1:8080/todos
// or switch the console to UTF-8 first (`chcp 65001`).
// Ids are version-7 UUIDs (time first), and rows come back in id order: oldest first.
type Todo = { id: string; title: string; done: boolean };

const todos: Table<Todo> = table("todos");

function fail(status: int, code: string, message: string): HttpResponse {
  return http.json(status, json.encode({ error: { code, message } }));
}

function list(db: Db, req: HttpRequest): HttpResponse {
  const done = req.query.get("done");
  if (done.kind === "none") {
    return http.json(200, json.encode({ items: db.all(todos) }));
  }
  if (done.value !== "true" && done.value !== "false") {
    return fail(400, "BAD_REQUEST", "done must be true or false");
  }
  return http.json(200, json.encode({ items: db.findBy(todos, "done", done.value === "true") }));
}

function create(db: Db, rand: Rand, clock: Clock, body: string): HttpResponse {
  const input = json.decode<{ title: string }>(body);
  if (input.kind === "err") {
    return fail(400, "BAD_REQUEST", input.error);
  }
  const title = input.value.title.trim();
  if (str.charCount(title) === 0 || str.charCount(title) > 200) {
    return fail(400, "BAD_REQUEST", "title must have 1 to 200 characters");
  }
  const saved = db.insert(todos, { id: rand.uuidV7(clock), title, done: false });
  if (saved.kind === "err") {
    return fail(500, "INTERNAL", "id collision");
  }
  const res = http.json(201, json.encode(saved.value));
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
  return http.json(200, json.encode(saved.value));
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
