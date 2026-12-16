type Shape =
  | { kind: "circle"; r: int }
  | { kind: "rect"; w: int; h: int }
  | { kind: "label"; text: string; size: int };

type Ev = { type: "add"; n: int } | { type: "reset" } | { type: "name"; who: string };

function area(s: Shape): int {
  switch (s.kind) {
    case "circle":
      return 3 * s.r * s.r;
    case "rect":
      return s.w * s.h;
    case "label":
      return str.charCount(s.text) * s.size;
  }
}

type Color = "red" | "green" | "blue";

function hex(c: Color): string {
  switch (c) {
    case "red":
      return "f00";
    case "green":
    case "blue":
      return c === "green" ? "0f0" : "00f";
  }
}

function parsePos(t: string): Result<int, string> {
  const n = toInt(t);
  if (n.kind === "none") {
    return err(`not a number: ${t}`);
  }
  if (n.value < 0) {
    return err("negative");
  }
  return ok(n.value);
}

function firstBig(xs: int[], min: int): Option<int> {
  for (const x of xs) {
    if (x >= min) {
      return some(x);
    }
  }
  return none();
}

export function main(): int {
  const shapes: Shape[] = [
    { kind: "circle", r: 2 },
    { kind: "rect", w: 3, h: 4 },
    { kind: "label", text: "héllo", size: 2 },
  ];
  let total = 0;
  for (const s of shapes) {
    total = total + area(s);
  }
  const evs: Ev[] = [
    { type: "add", n: 5 },
    { type: "name", who: "kim" },
    { type: "add", n: 7 },
    { type: "reset" },
    { type: "add", n: 1 },
  ];
  let acc = 0;
  let names = "";
  for (const e of evs) {
    switch (e.type) {
      case "add": {
        acc = acc + e.n;
        break;
      }
      case "reset":
        acc = 0;
        break;
      case "name":
        names = `${names}${e.who}/`;
        break;
    }
  }
  let log = "";
  for (const t of ["12", "x", "-3", "40"]) {
    const r = parsePos(t);
    if (r.kind === "ok") {
      log = `${log}ok${r.value};`;
    } else {
      log = `${log}${r.error};`;
    }
  }
  const fb = firstBig([1, 5, 9], 4);
  const nb = firstBig([1, 2], 4);
  const label = shapes[2];
  let lt = "";
  if (label.kind === "some") {
    const v = label.value;
    if (v.kind === "label") {
      lt = v.text;
    }
  }
  const same = equals(shapes[1], some({ kind: "rect", w: 3, h: 4 }));
  const colors: Color[] = ["blue", "red", "green"];
  const hexes = colors.map((c) => hex(c)).join("");
  const bad = json.fromStr("{oops");
  let badText = "";
  if (bad.kind === "err") {
    badText = bad.error;
  }
  const good = json.fromStr("{\"b\":[1,2.5,\"x\",null,true],\"a\":{}}");
  let goodText = "";
  if (good.kind === "ok") {
    goodText = json.toString(good.value);
  }
  const text = `${hexes}|${badText}|${goodText}|${total}|${acc}|${names}|${log}|${unwrapOr(fb, -1)}|${unwrapOr(nb, -1)}|${lt}|${same}|${json.toString(json.encode(shapes))}`;
  let h = 7;
  for (const c of str.chars(text)) {
    h = (h * 31 + str.cmp(c, "a") + str.charCount(c) + 3) % 1000000007;
  }
  return h;
}
