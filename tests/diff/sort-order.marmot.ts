// Sorting calls the compare function exactly as Node (V8's TimSort) does: the same pairs in
// the same order, so counting calls, an inconsistent compare function or a `number` result
// gives the same output.

type Item = { name: string; price: number };

function pseudo(n: number, seed: number): number[] {
  const out: number[] = [];
  let x = seed;
  for (let i = 0; i < n; i++) {
    x = (x * 1103515245 + 12345) % 2147483648;
    out.push(x % 1000);
  }
  return out;
}

function traced(xs: number[]): string {
  let calls = 0;
  let trace = "";
  const sorted = xs.toSorted((a, b) => {
    calls++;
    if (calls <= 40) {
      trace += `${a}:${b} `;
    }
    return a - b;
  });
  return `${calls} ${trace}| ${sorted.slice(0, 8).join(",")}`;
}

function countOnly(xs: number[]): number {
  let calls = 0;
  const ys = [...xs];
  ys.sort((a, b) => {
    calls++;
    return b - a;
  });
  return calls;
}

function inconsistent(xs: number[]): string {
  let k = 0;
  return xs
    .toSorted(() => {
      k++;
      return k % 3 === 0 ? 1 : -1;
    })
    .join(",");
}

export function main(cli: Cli): Exit {
  const lines: string[] = [];
  const items: Item[] = [
    { name: "pear", price: 2.5 },
    { name: "fig", price: 1 },
    { name: "kiwi", price: 2.5 },
    { name: "plum", price: 0.75 },
  ];
  lines.push(items.toSorted((a, b) => a.price - b.price).map((i) => i.name).join(","));
  lines.push(items.toSorted((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0)).map((i) => i.name).join(","));
  lines.push([3, 1, 2].toSorted((a, b) => b - a).join(","));
  lines.push(traced([5, 3, 9, 1, 7, 2]));
  lines.push(traced(pseudo(70, 7)));
  lines.push(traced(pseudo(300, 11)));
  const runs: number[] = [];
  for (let i = 0; i < 200; i++) {
    runs.push(i % 50 < 25 ? i : 1000 - i);
  }
  lines.push(traced(runs));
  lines.push(`${countOnly(pseudo(1000, 3))} ${countOnly(pseudo(5000, 5))}`);
  lines.push(inconsistent(pseudo(40, 9)));
  lines.push(inconsistent(pseudo(200, 13)));
  lines.push([0.5, NaN, -1, 2].toSorted((a, b) => a - b).join(","));
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
