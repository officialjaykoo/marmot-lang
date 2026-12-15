// Map-heavy word counting: 400k string keys into a Map, then the top entries.
export function main(cli: Cli): Exit {
  let counts = new Map<string, number>();
  let seed = 5;
  for (let i = 0; i < 400000; i++) {
    seed = (seed * 48271) % 2147483647;
    const key = `w${seed % 5000}`;
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const entries: string[] = [];
  let best = 0;
  let bestKey = "";
  for (const [k, v] of counts) {
    if (v > best || (v === best && k < bestKey)) {
      best = v;
      bestKey = k;
    }
    entries.push(k);
  }
  const out = `distinct ${entries.length}\nbest ${bestKey} ${best}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
