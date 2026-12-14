type Item = { name: string; next: string | null; tag?: string };

function find(xs: Item[], n: string): Item | undefined {
  for (const x of xs) {
    if (x.name === n) {
      return x;
    }
  }
  return undefined;
}

function label(v: string | null): string {
  if (v === null) {
    return "none";
  }
  return v.toUpperCase();
}

function len(v: string | undefined): number {
  return v?.length ?? -1;
}

function truthy(s: string | null, n: number): string {
  let out = "";
  if (s) {
    out += "s:" + s;
  }
  if (!n) {
    out += " n0";
  }
  if (n) {
    out += " n";
  }
  return out;
}

export function main(cli: Cli): Exit {
  const xs: Item[] = [{ name: "a", next: "b" }, { name: "b", next: null, tag: "t" }];
  const a = find(xs, "a");
  const z = find(xs, "z");
  let best: number | null = null;
  for (const v of [3, 1, 2]) {
    if (best === null || v < best) {
      best = v;
    }
  }
  const lines = [
    label(a?.next ?? null),
    label(null),
    `${len("abc")} ${len(undefined)} ${len(z?.name)}`,
    `${a !== undefined} ${z === undefined} ${z == null}`,
    truthy("x", 0) + "|" + truthy(null, 2.5) + "|" + truthy("", NaN),
    `${best ?? -1}`,
    xs[1]?.tag ?? "no tag",
    xs[0]?.tag ?? "no tag",
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
