// Several requests at once (`crates/marmot-cli/tests/concurrent.rs`): a slow request does not hold
// up a fast one, and each request's database work is one transaction, so concurrent
// read-then-write increments never lose an update and a crashed request changes nothing.

type Counter = { id: string; n: int };

function spin(k: int): int {
  let x = 0;
  for (let i = 0; i < k; i++) {
    x = (x + i) % 1000003;
  }
  return x;
}

function count(db: Db): int {
  const counters: Table<Counter> = table("counters");
  const cur = db.get(counters, "c");
  return cur.kind === "some" ? cur.value.n : 0;
}

export function handle(req: HttpRequest, db: Db): HttpResponse {
  const counters: Table<Counter> = table("counters");
  if (http.match(req, "GET", "/slow").kind === "some") {
    return http.text(200, `${spin(300000000)}`);
  }
  if (http.match(req, "GET", "/fast").kind === "some") {
    return http.text(200, "fast");
  }
  if (http.match(req, "GET", "/count").kind === "some") {
    return http.text(200, `${count(db)}`);
  }
  if (http.match(req, "POST", "/inc").kind === "some") {
    const n = count(db);
    // time between the read and the write, where another request could slip in
    const w = spin(300000);
    const next = { id: "c", n: n + 1 + w - w };
    const r = n === 0 ? db.insert(counters, next) : db.update(counters, next);
    return http.text(r.kind === "ok" ? 200 : 500, "");
  }
  if (http.match(req, "POST", "/boom").kind === "some") {
    const r = db.update(counters, { id: "c", n: count(db) + 1000 });
    // crashes (division by zero) after writing: the write is rolled back
    return http.text(200, `${intDiv(1, r.kind === "ok" ? 0 : 0)}`);
  }
  return http.empty(404);
}
