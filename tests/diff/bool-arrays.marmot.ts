// boolean arrays: every operation on arrays made by a literal and changed by push and assignment
function flip(xs: boolean[]): boolean[] {
  const ys = [...xs];
  ys[0] = !ys[0];
  ys.push(true);
  return ys;
}

function countTrue(xs: boolean[]): number {
  let n = 0;
  for (const x of xs) if (x) n++;
  return n;
}

export function main(cli: Cli): Exit {
  let out = "";
  const flags: boolean[] = [];
  for (let i = 0; i < 20; i++) flags.push(i % 3 === 0);
  flags[4] = true;
  flags[5] = false;
  flags[20] = true;
  out += `${flags.length} ${countTrue(flags)} ${flags[4]} ${flags[5]} ${flags[20]} ${flags[21] ?? false}\n`;
  let a = [true, false, true];
  const b = [...a];
  a[1] = true;
  a.push(false);
  out += `${a.join(",")} | ${b.join(",")}\n`;
  const c = flip(a);
  out += `${a.join(",")} | ${c.join(",")} | ${b.join(",")}\n`;
  out += `${a.map((x) => !x).join(",")} ${a.filter((x) => x).length} ${a.some((x) => !x)} ${a.every((x) => x)}\n`;
  out += `${a.reduce((n, x) => (x ? n + 1 : n), 0)} ${a.indexOf(false)} ${a.includes(false)} ${a.lastIndexOf(true)}\n`;
  out += `${a.slice(1, 3).join(",")} ${a.concat([false]).join(",")} ${[...a, true].join(",")} ${JSON.stringify(a)}\n`;
  const grid: boolean[][] = [[true, false], [false, true]];
  grid[0] = [true, true];
  grid.push([false, false, true]);
  out += `${JSON.stringify(grid)} ${grid.length} ${grid[2].length} ${grid[0][1]}\n`;
  const d = [...a.toReversed(), false];
  out += `${d.join(",")} ${a.length} ${d.length} ${a.at(-1)} ${a.toSorted((x, y) => (x ? 1 : 0) - (y ? 1 : 0)).join(",")}\n`;
  let e = [true];
  e.pop();
  e.push(true);
  e = [false, ...e];
  out += `${e.join(",")} ${e.length}\n`;
  const sieve: boolean[] = [];
  for (let i = 0; i <= 50; i++) sieve.push(true);
  for (let i = 2; i <= 7; i++) {
    if (sieve[i]) for (let j = i * i; j <= 50; j += i) sieve[j] = false;
  }
  let ps = "";
  for (let i = 2; i <= 50; i++) if (sieve[i]) ps += `${i} `;
  out += ps + "\n";
  const big: boolean[] = [];
  for (let i = 0; i < 100000; i++) big.push(i % 7 === 0);
  const copy = [...big];
  big[3] = true;
  out += `${countTrue(big)} ${countTrue(copy)} ${big.length}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
