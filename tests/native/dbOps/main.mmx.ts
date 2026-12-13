type Todo = { id: string; title: string; done: boolean };

const todos: Table<Todo> = table("todos");

function ids(db: Db): string {
  return db
    .all(todos)
    .map((t) => t.id)
    .join(",");
}

export function main(cli: Cli, db: Db): Exit {
  const a = db.insert(todos, { id: "a", title: "milk", done: false });
  const b = db.insert(todos, { id: "b", title: "o'clock \"quoted\"", done: true });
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
  return { code: 0, stdout: out, stderr: "" };
}
