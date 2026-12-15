// Optional heap values in the nullable layout (the value itself or one shared missing value)
// through the runtime: equals, json.encode / json.decode, a Map, an array.
type Card = { title: string; note: string | null; next: Card | null };

function note(n: int): string | null {
  if (n % 2 === 0) return `n${n}`;
  return null;
}

function chain(n: int): Card | null {
  if (n <= 0) return null;
  return { title: `c${n}`, note: note(n), next: chain(n - 1) };
}

export function main(cli: Cli): Exit {
  const a = chain(3);
  const b = chain(3);
  const c = chain(2);
  const none: Card | null = null;
  const enc = json.stringify(json.encode(a));
  const back = json.decode<Card | null>(enc);
  const again = back.kind === "ok" ? equals(back.value, a) : false;
  const bare = json.decode<Card | null>(`{"title":"x","note":"y","next":null}`);
  const bareText = bare.kind === "ok" ? json.stringify(json.encode(bare.value)) : bare.error;
  const nul = json.decode<Card | null>("null");
  const nulText = nul.kind === "ok" ? json.stringify(json.encode(nul.value)) : nul.error;
  const m = new Map<string, Card>();
  m.set("a", { title: "m", note: null, next: a });
  const got = m.get("a");
  const miss = m.get("zzz");
  const notes = [a, none, b].map((x) => x?.note ?? "-").join(",");
  const out =
    `${equals(a, b)} ${equals(a, c)} ${equals(none, a)} ${equals(none, none)}\n` +
    `${enc}\n${again}\n${bareText}\n${nulText}\n` +
    `${got?.next?.title} ${miss === undefined} ${notes}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
