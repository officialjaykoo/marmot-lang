type Tag = { kind: "plain" } | { kind: "color"; hex: string };
type Note = { id: string; title: string; votes: int; price: decimal; tags: string[]; tag: Tag; seen: Option<int> };

function show(n: Note): string {
  const tag = n.tag;
  let t = "-";
  if (tag.kind === "color") {
    t = tag.hex;
  }
  return `${n.id}:${n.title}:${n.votes}:${dec.toString(n.price)}:${n.tags.join("+")}:${t}:${unwrapOr(n.seen, -1)}`;
}

export function main(cli: Cli, db: Db): Exit {
  const notes: Table<Note> = table("notes");
  const a: Note = { id: "b2", title: "Ünïcode ✓", votes: 3, price: dec.lit("19.990"), tags: ["x", "y"], tag: { kind: "color", hex: "#f00" }, seen: some(4) };
  const b: Note = { id: "a1", title: "plain", votes: 0, price: dec.fromInt(2), tags: [], tag: { kind: "plain" }, seen: none() };
  const r1 = db.insert(notes, a);
  const r2 = db.insert(notes, b);
  const dup = db.insert(notes, b);
  const up = db.update(notes, { ...b, votes: 9 });
  const missing = db.update(notes, { ...b, id: "zz" });
  const got = db.get(notes, "b2");
  const none1 = db.get(notes, "nope");
  const all = db.all(notes).map((n) => show(n));
  let gotText = "";
  if (got.kind === "some") {
    gotText = show(got.value);
  }
  const words = "one, two;three  four".split(/[,; ]+/);
  const caps = "a1b22c".split(/(\d+)/);
  const empty = "abc".split(/(?:)/);
  const look = "price: 42 USD".split(/(?<=\d) (?=[A-Z])/);
  const tests = [/^\d+$/.test("123"), /^\d+$/.test("12a"), /colou?r/.test("my color"), /(?<!x)y/.test("xy"), /\bcat\b/.test("a cat!")];
  const lines = [
    `${r1.kind} ${r2.kind} ${json.stringify(json.encode(dup))} ${up.kind} ${json.stringify(json.encode(missing))}`,
    gotText,
    none1.kind,
    all.join(" | "),
    words.join("/"),
    caps.join("/"),
    empty.join("/"),
    look.join("/"),
    tests.map((x) => `${x}`).join(","),
    `${"".split(/x/).length} ${"".split(/(?:)/).length}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
