// `JSON.stringify` writes what Node writes: key order, undefined, NaN, escapes, the space argument.
type Item = { id: number; tags: string[] };

function scalars(): string {
  const parts = [
    JSON.stringify(1),
    JSON.stringify(-0),
    JSON.stringify(1.5),
    JSON.stringify(1e21),
    JSON.stringify(1e-7),
    JSON.stringify(1.2345678901234568e20),
    JSON.stringify(NaN),
    JSON.stringify(Infinity),
    JSON.stringify(-Infinity),
    JSON.stringify(true),
    JSON.stringify("plain"),
    JSON.stringify('quote " back \\ slash'),
    JSON.stringify("line\nbreak\ttab\r\u0001\u001f\u007f"),
    JSON.stringify("café ☃ 😀   "),
    JSON.stringify(""),
  ];
  return parts.join("|");
}

function arrays(): string {
  const xs = [1, 2, 3];
  const nested: number[][] = [[1, 2], [], [3]];
  const mixed: number[] = [1.5, NaN, Infinity, -0];
  const empty: number[] = [];
  return [JSON.stringify(xs), JSON.stringify(nested), JSON.stringify(mixed), JSON.stringify(empty)].join("|");
}

function objects(): string {
  const name = "ann";
  const age = 30;
  const maybe: number | undefined = undefined;
  const there: number | undefined = 5;
  const none: string | null = null;
  const parts = [
    JSON.stringify({ name, age }),
    JSON.stringify({ age, name }),
    JSON.stringify({ z: 1, a: 2, m: 3 }),
    JSON.stringify({ a: 1, maybe, c: 3 }),
    JSON.stringify({ a: 1, there, c: 3 }),
    JSON.stringify({ none, name }),
    JSON.stringify({}),
    JSON.stringify({ only: [{ deep: true, ok: "yes" }] }),
    JSON.stringify([{ id: 1, tags: ["a"] }, { id: 2, tags: ["b", "c"] }]),
    JSON.stringify({ items: [{ k: 1, v: "x" }, { k: 2, v: "y" }], total: 2 }),
    JSON.stringify([maybe, there]),
  ];
  return parts.join("|");
}

function single(item: Item): string {
  const one = { only: 1 };
  return JSON.stringify(one) + "|" + JSON.stringify({ item: { x: 1 } }) + "|" + JSON.stringify(item.tags);
}

function spaces(): string {
  const none: string | null = null;
  const nothing: number[] = [];
  const v = { a: 1, b: [{ c: none }, { c: none }], d: {}, e: nothing, f: "s" };
  const parts = [
    JSON.stringify(v, null, 2),
    JSON.stringify(v, null, 4),
    JSON.stringify(v, null, "\t"),
    JSON.stringify(v, null, "--"),
    JSON.stringify(v, null, 0),
    JSON.stringify(v, null, 11),
    JSON.stringify(v, null, "12345678901234"),
    JSON.stringify([[1, 2], [3]], null, 1),
    JSON.stringify(5, null, 2),
        JSON.stringify({}, null, 2),
    JSON.stringify(nothing, null, 2),
  ];
  return parts.join("\n#\n");
}

export function main(cli: Cli): Exit {
  const item: Item = { id: 1, tags: ["x", "y"] };
  const lines = [scalars(), arrays(), objects(), single(item), spaces()];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
