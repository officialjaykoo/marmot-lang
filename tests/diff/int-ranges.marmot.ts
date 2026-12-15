// Overflow checks removed by range facts (batch 4) must not change any result.
function sieve(n: number): number {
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

function down(n: number): string {
  let out = "";
  let i = n;
  while (i > -7) {
    out += `${i * 3 - 1},`;
    i -= 2;
  }
  return out;
}

function nearLimit(): string {
  const top = 9007199254740991;
  let s = "";
  for (let i = top - 3; i <= top; i++) s += `${i - 1} `;
  let k = top - 2;
  while (k < top) {
    k++;
    s += `${k} `;
  }
  return s;
}

function branches(xs: number[]): number {
  let total = 0;
  for (let i = 0; i < xs.length; i++) {
    let step = 1;
    if (xs[i] > 2) step = 3;
    else step = 2;
    total = total + step * i;
  }
  return total;
}

function mods(n: number): number {
  let h = 7;
  for (let i = 0; i < n; i++) h = (h * 31 + (i % 13)) % 1000003;
  return h;
}

export function main(cli: Cli): Exit {
  const lines = [
    `sieve ${sieve(1000)} ${sieve(2)} ${sieve(0)}`,
    `down ${down(5)}`,
    `near ${nearLimit()}`,
    `branches ${branches([1, 5, 2, 7, 3])}`,
    `mods ${mods(5000)}`,
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
