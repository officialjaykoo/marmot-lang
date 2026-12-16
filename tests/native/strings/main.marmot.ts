type Word = { text: string; n: int };

function shout(w: Word): string {
  return `${w.text.toUpperCase()}!${w.n}`;
}

export function main(): int {
  const raw = "  Hello, 세계, marmot  ";
  const parts = raw.trim().split(", ");
  let total = 0;
  let joined = "";
  for (const p of parts) {
    const w: Word = { text: p, n: str.charCount(p) };
    joined = joined + shout(w) + "|";
    total += w.n;
  }
  const head = str.sliceChars(joined, 0, 4);
  const rest = str.stripPrefix(joined, "HELLO");
  let tail = "";
  if (rest.kind === "some") {
    tail = rest.value;
  }
  const same = head === "HELL" && joined.startsWith("HE") && joined.includes("세계") && !joined.endsWith("x");
  const cmp = str.cmp("a", "b") + str.cmp("b", "a") + str.cmp("가", "가");
  const rep = "a-b-c".replaceAll("-", "$&$&");
  const n = unwrapOr(toInt("42"), 0) + unwrapOr(toInt("x"), 7);
  const chars = str.chars("ab세");
  return total + (same ? 1000 : 0) + cmp + str.charCount(rep) * 100 + n + str.charCount(tail) * 10000 + chars.length;
}
