type Shape = { kind: "circle"; r: float } | { kind: "rect"; w: float; h: float };
type Box = { label: string; shape: Shape; mode: "on" | "off" };
type Wrap = { box: Box };

function area(w: Wrap): string {
  if (w.box.shape.kind === "circle") {
    return `circle ${w.box.shape.r}`;
  }
  return `rect ${w.box.shape.w * w.box.shape.h}`;
}

function title(text: string): string {
  const r = json.fromStr(text);
  if (r.kind === "err") {
    return r.error;
  }
  const t = json.get(r.value, "title");
  if (t.kind === "none") {
    return "missing";
  }
  if (t.value.kind !== "string") {
    return `not a string: ${t.value.kind}`;
  }
  return t.value.value.toUpperCase();
}

function mode(b: Box): string {
  switch (b.shape.kind) {
    case "circle":
      return `${b.mode} round ${b.shape.r}`;
    case "rect":
      return `${b.mode} square ${b.shape.w}`;
  }
}

export function main(cli: Cli): Exit {
  const c: Wrap = { box: { label: "a", shape: { kind: "circle", r: 1.5 }, mode: "on" } };
  const q: Wrap = { box: { label: "b", shape: { kind: "rect", w: 2, h: 3 }, mode: "off" } };
  const lines = [
    area(c),
    area(q),
    title(`{"title":"milk"}`),
    title(`{"title":5}`),
    title(`{}`),
    mode(c.box),
    mode(q.box),
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
