// Typed arrays (batch 4): element conversions, out-of-range reads and writes, and the methods
// marmot accepts give exactly the Node result.
function conversions(): string {
  const a = new Int8Array(4);
  a[0] = 127;
  a[1] = 128;
  a[2] = -129;
  a[3] = 3.9;
  const u = new Uint8Array(4);
  u[0] = 256;
  u[1] = -1;
  u[2] = 1.5;
  u[3] = -0.5;
  const c = new Uint8ClampedArray(5);
  c[0] = 300;
  c[1] = -5;
  c[2] = 1.5;
  c[3] = 2.5;
  c[4] = 254.5;
  const s = new Int16Array(2);
  s[0] = 40000;
  s[1] = -40000;
  const w = new Uint16Array(2);
  w[0] = 70000;
  w[1] = -2;
  const i32 = new Int32Array(3);
  i32[0] = 2147483648;
  i32[1] = 4294967297;
  i32[2] = -1.75;
  const u32 = new Uint32Array(2);
  u32[0] = -1;
  u32[1] = 4294967296.5;
  const f = new Float32Array(2);
  f[0] = 0.1;
  f[1] = 16777217;
  const d = new Float64Array(2);
  d[0] = 0.1;
  d[1] = 7;
  return [a.join(), u.join(), c.join(), s.join(), w.join(), i32.join(), u32.join(), f.join(), d.join()].join(" | ");
}

function nanAndInfinity(): string {
  const big = 1e300;
  const nan = 0 / 0;
  const inf = big * big;
  const a = new Int32Array(3);
  a[0] = nan;
  a[1] = inf;
  a[2] = -inf;
  const c = new Uint8ClampedArray(3);
  c[0] = nan;
  c[1] = inf;
  c[2] = -inf;
  const f = new Float64Array(2);
  f[0] = nan;
  f[1] = -inf;
  return `${a.join()} ${c.join()} ${f.join()}`;
}

function outOfRange(): string {
  const a = new Int32Array(3);
  a[5] = 9;
  a[-1] = 9;
  const r = a[7];
  const n = a[1];
  return `${a.length} ${a.join()} ${r === undefined} ${n} ${a[2] ?? -1} ${a[9] ?? -1}`;
}

function fromAndLoops(): string {
  const xs = [1, 2, 3.5, -4];
  const a = Float64Array.from(xs);
  const b = Int16Array.from(xs);
  const c = new Uint8Array(xs);
  let sum = 0;
  for (const x of a) sum += x;
  let isum = 0;
  for (let i = 0; i < b.length; i++) isum += b[i];
  const copy = new Int8Array(b);
  return `${sum} ${isum} ${c.join("-")} ${copy.join()} ${[...b].length}`;
}

function methods(): string {
  const a = new Int32Array([5, 1, 4, 1, 3]);
  const parts: string[] = [];
  parts.push(`${a.indexOf(1)} ${a.lastIndexOf(1)} ${a.includes(4)} ${a.includes(9)} ${a.indexOf(1, 2)}`);
  parts.push(`${a.at(-1) ?? 0} ${a.at(10) ?? -1}`);
  parts.push(a.slice(1, 3).join());
  parts.push(a.slice(-2).join());
  parts.push(a.toSorted().join());
  parts.push(a.toReversed().join());
  parts.push(a.with(0, 99).join());
  parts.push(a.join());
  parts.push(a.toString());
  const f = new Float64Array([3, -1, 0.5, 10]);
  parts.push(f.toSorted().join());
  return parts.join(" / ");
}

function changes(): string {
  const a = new Int32Array([5, 1, 4, 1, 3]);
  a.sort();
  const sorted = a.join();
  a.reverse();
  const rev = a.join();
  a.fill(7, 1, 3);
  const filled = a.join();
  a.set([8, 9], 3);
  const set = a.join();
  const b = new Uint8Array(3);
  b.fill(300);
  const c = new Float32Array(4);
  c.set(new Float32Array([0.5, 1.5]), 1);
  return `${sorted} ${rev} ${filled} ${set} ${b.join()} ${c.join()}`;
}

function copies(): string {
  const a = new Int32Array([1, 2, 3]);
  const b = a.slice();
  b[0] = 100;
  const f = new Float64Array(3);
  f.fill(2.5);
  return `${a.join()} ${b.join()} ${f.join()}`;
}

export function main(cli: Cli): Exit {
  const lines = [conversions(), nanAndInfinity(), outOfRange(), fromAndLoops(), methods(), changes(), copies()];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
