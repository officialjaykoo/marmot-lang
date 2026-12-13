type Todo = { id: string; title: string; done: boolean; rank: int; score: float; kind: "home" | "work" };

const todos: Table<Todo> = table("todos");

function ids(db: Db): string {
  return db
    .all(todos)
    .map((t) => t.id)
    .join(",");
}

function names(rows: Todo[]): string {
  return rows.map((t) => t.id).join(",");
}

export function main(cli: Cli, db: Db): Exit {
  const a = db.insert(todos, { id: "a", title: "milk", done: false, rank: 1, score: 0.5, kind: "home" });
  const b = db.insert(todos, { id: "b", title: "o'clock \"quoted\"", done: true, rank: 2, score: 1.5, kind: "work" });
  const gone = db.delete(todos, "a");
  const again = db.delete(todos, "a");
  const odd = db.delete(todos, "x' OR '1'='1");
  let out = `${a.kind} ${b.kind} ${ids(db)}\n`;
  if (gone.kind === "ok") {
    out = `${out}deleted ${gone.value.title}\n`;
  }
  if (again.kind === "err") {
    out = `${out}again ${again.error}\n`;
  }
  if (odd.kind === "err") {
    out = `${out}odd ${odd.error} ${ids(db)}\n`;
  }
  const c = db.insert(todos, { id: "c", title: "x' OR '1'='1", done: false, rank: 2, score: 1.5, kind: "work" });
  out = `${out}${c.kind} done=[${names(db.findBy(todos, "done", true))}] rank2=[${names(db.findBy(todos, "rank", 2))}]`;
  out = `${out} score=[${names(db.findBy(todos, "score", 1.5))}] work=[${names(db.findBy(todos, "kind", "work"))}]`;
  out = `${out} inj=[${names(db.findBy(todos, "title", "x' OR '1'='1"))}] none=[${names(db.findBy(todos, "title", "nope"))}]\n`;
  return { code: 0, stdout: out, stderr: "" };
}
