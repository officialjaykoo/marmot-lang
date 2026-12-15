// Inline array reads and writes (batch 4): bounds checks instead of Option records, in-place
// writes and appends, shared copies left alone.
function hits(flags: boolean[], at: number[]): number {
  let n = 0;
  for (const i of at) {
    if (flags[i]) n++;
  }
  return n;
}

function firstOr(xs: string[], i: number): string {
  return xs[i] ?? "none";
}

function sumGuarded(xs: number[]): number {
  let s = 0;
  let i = 0;
  while (i <= xs.length) {
    const x = xs[i];
    if (x !== undefined) s += x;
    i++;
  }
  return s;
}

export function main(cli: Cli): Exit {
  const flags: boolean[] = [];
  for (let i = 0; i <= 20; i++) flags.push(i % 3 === 0);
  for (let j = 4; j <= 20; j += 4) flags[j] = false;
  flags[21] = true;
  const copy = [...flags];
  copy[0] = false;
  const words = ["a", "b"];
  words.push("c");
  const more = words;
  const grown: string[] = [];
  for (let i = 0; i < 100; i++) grown.push(`w${i}`);
  grown[50] = "fifty";
  const lines = [
    `hits ${hits(flags, [0, 3, 4, 6, 12, 21, 22, -1, 100])}`,
    `flags ${flags.length} ${flags[0]} ${copy[0]} ${flags[21]}`,
    `first ${firstOr(words, 0)} ${firstOr(words, 2)} ${firstOr(words, 3)} ${firstOr(words, -1)} ${more.length}`,
    `sum ${sumGuarded([1, 2, 3, 4.5])}`,
    `grown ${grown.length} ${grown[50]} ${grown[99]} ${grown[100] ?? "-"}`,
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
