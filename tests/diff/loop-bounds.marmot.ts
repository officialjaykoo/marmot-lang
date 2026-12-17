// Loops whose array reads and writes need no bounds check (the compiler runs a checked copy of
// the loop when its one test before the loop fails): the result is the same either way.
function sumAll(xs: number[]): number {
  let s = 0;
  for (let i = 0; i < xs.length; i++) s += xs[i];
  return s;
}

function sumFirst(xs: number[], n: number): number {
  // n may be past the end: the elements there are undefined
  let s = 0;
  for (let i = 0; i < n; i++) s += xs[i] ?? 1000;
  return s;
}

function sumFrom(xs: number[], from: number): number {
  let s = 0;
  for (let i = from; i < 3; i++) s += xs[i] ?? 100;
  return s;
}

function sieve(n: number): number {
  // a `number` bound: no versioned loop
  const flags: boolean[] = [];
  for (let i = 0; i <= n; i++) flags.push(true);
  let count = 0;
  for (let i = 2; i <= n; i++) {
    if (flags[i]) {
      count++;
      for (let j = i * 2; j <= n; j += i) flags[j] = false;
    }
  }
  return count;
}

function sieveConst(): number {
  const n = 100;
  const flags: boolean[] = [];
  for (let i = 0; i <= n; i++) flags.push(true);
  let count = 0;
  for (let i = 2; i <= n; i++) {
    if (flags[i]) {
      count++;
      for (let j = i * 2; j <= n; j += i) flags[j] = false;
    }
  }
  return count;
}

function doubled(xs: number[]): number[] {
  let ys = [...xs];
  for (let i = 0; i < ys.length; i++) ys[i] = ys[i] * 2;
  return ys;
}

function middle(xs: number[]): string {
  // the counter changes in the middle of the body: the read after it is checked
  const out: string[] = [];
  let i = 0;
  while (i < xs.length) {
    const a = xs[i];
    i++;
    out.push(`${a}/${xs[i] ?? -1}`);
  }
  return out.join(" ");
}

function stops(xs: number[]): string {
  let found = -1;
  let total = 0;
  for (let i = 0; i < xs.length; i++) {
    if (xs[i] < 0) continue;
    if (xs[i] > 50) {
      found = i;
      break;
    }
    total += xs[i];
  }
  return `${found} ${total}`;
}

function firstBig(xs: number[], limit: number): number {
  let i = 0;
  while (i < xs.length && xs[i] <= limit) i++;
  return i;
}

function checked(xs: number[]): string {
  try {
    let s = 0;
    for (let i = 0; i < xs.length; i++) {
      if (xs[i] === 3) throw new Error(`three at ${i}`);
      s += xs[i];
    }
    return `sum ${s}`;
  } catch (e) {
    return e instanceof Error ? e.message : "?";
  }
}

function copyInto(src: number[], into: number[]): number[] {
  const dst = [...into];
  for (let i = 0; i < src.length; i++) dst[i] = src[i] + 1;
  return dst;
}

function words(ws: string[]): string {
  let out = "";
  for (let i = 0; i < ws.length; i++) out += ws[i].toUpperCase();
  return out;
}

export function main(cli: Cli): Exit {
  const xs = [1, 2, 3, 4.5];
  const t = new Float64Array(6);
  for (let i = 0; i < t.length; i++) t[i] = i * 1.5;
  for (let i = 0; i < t.length; i++) t[i] = t[i] * 2;
  const k = new Int32Array(5);
  for (let i = 0; i < 5; i++) k[i] = i * 1000000000;
  const c = new Uint8ClampedArray(4);
  for (let i = 0; i < c.length; i++) c[i] = i * 100;
  const bs = new BitSet(70, false);
  for (let i = 3; i < 70; i += 3) bs.set(i, true);
  let ones = 0;
  for (let i = 0; i < bs.length; i++) if (bs.get(i)) ones++;
  const shared = [5, 6, 7];
  const fresh = doubled(shared);
  const flags = [true, false, true];
  const flags2 = flags.slice();
  for (let i = 0; i < flags2.length; i++) flags2[i] = !flags2[i];
  const lines = [
    `sumAll ${sumAll(xs)} ${sumAll([])}`,
    `sumFirst ${sumFirst(xs, 2)} ${sumFirst(xs, 6)} ${sumFirst(xs, -1)}`,
    `sumFrom ${sumFrom(xs, 0)} ${sumFrom(xs, -2)} ${sumFrom(xs, 2)}`,
    `sieve ${sieve(100)} ${sieve(1)} ${sieve(2)} ${sieveConst()}`,
    `doubled ${fresh.join(",")} ${shared.join(",")}`,
    `middle ${middle([7, 8, 9])}`,
    `stops ${stops([1, -5, 20, 60, 70])} ${stops([1, 2])}`,
    `firstBig ${firstBig([1, 2, 30, 4], 10)} ${firstBig([1, 2], 10)}`,
    `checked ${checked([1, 2, 3])} ${checked([1, 2])}`,
    `copyInto ${copyInto([1, 2], [0, 0, 9]).join(",")}`,
    `words ${words(["a", "b", "c"])}`,
    `typed ${t.join(",")} ${k.join(",")} ${c.join(",")}`,
    `bits ${ones} ${bs.countOnes()}`,
    `flags ${flags.join(",")} ${flags2.join(",")}`,
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
