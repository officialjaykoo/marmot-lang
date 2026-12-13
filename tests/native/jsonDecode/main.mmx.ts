type Todo = {
  title: string;
  done: boolean;
  tags: string[];
  kind: "home" | "work";
  note: Option<string>;
  price: decimal;
  counts: Map<string, int>;
};

type Shape = { kind: "circle"; r: float } | { kind: "rect"; w: float; h: float };

type Tree = { name: string; kids: Tree[] };

function todo(text: string): string {
  const r = json.decode<Todo>(text);
  if (r.kind === "err") {
    return r.error;
  }
  const t = r.value;
  const n = t.note;
  const note = n.kind === "some" ? n.value : "-";
  return `${t.title} ${t.done} [${t.tags.join(",")}] ${t.kind} ${note} ${dec.toString(t.price)} ${map.keys(t.counts).length}`;
}

function shape(text: string): string {
  const r = json.decode<Shape>(text);
  if (r.kind === "err") {
    return r.error;
  }
  const s = r.value;
  if (s.kind === "circle") {
    return `circle ${s.r}`;
  }
  return `rect ${s.w}x${s.h}`;
}

function size(t: Tree): int {
  return t.kids.length;
}

function tree(text: string): string {
  const r = json.decode<Tree>(text);
  if (r.kind === "err") {
    return r.error;
  }
  return `${r.value.name} ${size(r.value)}`;
}

export function main(cli: Cli): Exit {
  const lines = [
    todo(`{"title":"milk","done":false,"tags":["a","b"],"kind":"home","note":"2L","price":"1.50","counts":{"x":1}}`),
    todo(`{"title":"milk","done":false,"tags":[],"kind":"work","price":2,"counts":{},"extra":true}`),
    todo(`{"title":"milk","done":false,"tags":["a",3],"kind":"home","price":"1","counts":{}}`),
    todo(`{"title":"milk","done":false,"tags":[],"kind":"play","price":"1","counts":{}}`),
    todo(`{"done":false,"tags":[],"kind":"home","price":"1","counts":{}}`),
    todo(`{"title":"milk","done":"no","tags":[],"kind":"home","price":"1","counts":{}}`),
    todo(`{"title":"milk","done":false,"tags":[],"kind":"home","price":"1","counts":{"a b":"1"}}`),
    todo(`[1,2]`),
    todo(`{"title":`),
    shape(`{"kind":"circle","r":2}`),
    shape(`{"kind":"rect","w":2,"h":3.5}`),
    shape(`{"kind":"rect","w":2}`),
    shape(`{"kind":"star"}`),
    tree(`{"name":"root","kids":[{"name":"a","kids":[]},{"name":"b","kids":[]}]}`),
    tree(`{"name":"root","kids":[{"name":"a","kids":[{"name":1,"kids":[]}]}]}`),
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
