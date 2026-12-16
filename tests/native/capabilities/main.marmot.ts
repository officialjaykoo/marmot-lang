type Pair<A, B> = { first: A; second: B };
type Box<T> = { items: T[]; label: string };

function pair<A, B>(a: A, b: B): Pair<A, B> {
  return { first: a, second: b };
}

function swap<A, B>(p: Pair<A, B>): Pair<B, A> {
  return { first: p.second, second: p.first };
}

function firstOr<T>(xs: T[], d: T): T {
  return unwrapOr(xs[0], d);
}

function boxed<T>(xs: T[], label: string): Box<T> {
  return { items: xs, label };
}

function describe(fs: Fs, path: string): string {
  const r = fs.readToString(path);
  switch (r.kind) {
    case "ok":
      return `${path}=${r.value}`;
    case "err":
      return `${path}!${r.error}`;
  }
}

export function main(cli: Cli, fs: Fs, rand: Rand, clock: Clock): Exit {
  const p = pair("x", 3);
  const q = swap(p);
  const nums = boxed([3, 1, 2], "n");
  const words = boxed(["b", "a"], "w");
  const empty: int[] = [];
  const f = firstOr(nums.items, 0) + firstOr(empty, 9);
  const w = firstOr(words.items, "?");
  const written = fs.writeString("data/out.txt", `${q.first}-${q.second}-${f}-${w}`);
  let wn = -1;
  if (written.kind === "ok") {
    wn = written.value;
  }
  const w2 = fs.writeString("data/sub/z.txt", "héllo");
  const listed = fs.listFiles("data");
  let files = "";
  if (listed.kind === "ok") {
    files = listed.value.join(",");
  }
  const id = crypto.randomUUID();
  const parts = id.split("-").map((x) => str.charCount(x));
  const t0 = clock.nowMs();
  const sane = t0 > 1700000000000 && clock.nowMs() >= t0 && id !== crypto.randomUUID();
  const lines = [
    `uuid ${parts.map((n) => `${n}`).join(".")} ${str.sliceChars(id, 14, 15)} ${sane}`,
    describe(fs, "data/out.txt"),
    describe(fs, "data/sub/z.txt"),
    describe(fs, "data/missing.txt"),
    describe(fs, "../escape.txt"),
    `wrote ${wn} ${w2.kind}`,
    `files ${files}`,
    `args ${cli.args.join(" ")}`,
    `flags ${map.keys(cli.flags).join(",")} mode=${unwrapOr(cli.flags.get("mode"), "-")} n=${unwrapOr(cli.flags.get("n"), "-")}`,
    `${nums.label}${words.label} ${equals(swap(q), p)}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
