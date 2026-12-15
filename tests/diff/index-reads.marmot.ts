// `xs[i]` without `??`: out-of-range reads are `undefined` as in TS.
function truthiness(): string {
  const nums = [3, 0, 5];
  const flags = [true, false];
  const words = ["a", ""];
  const out: string[] = [];
  for (let i = 0; i < 5; i++) {
    let s = "";
    if (nums[i]) s += "n";
    if (!nums[i]) s += "N";
    if (flags[i]) s += "f";
    if (!flags[i]) s += "F";
    if (words[i]) s += "w";
    if (nums[i] && flags[i]) s += "&";
    if (nums[i] || words[i]) s += "|";
    out.push(s);
  }
  return out.join(",");
}

function compare(): string {
  const xs = [3, 0, 5];
  const ys: number[] = [1.5, 2.5];
  const out: string[] = [];
  for (let i = -1; i < 5; i++) {
    out.push(`${xs[i] < 4}${xs[i] <= 3}${xs[i] > 0}${xs[i] >= 5}${ys[i] > 2}${xs[i] === 3}${xs[i] !== 3}${ys[i] === 2.5}`);
    out.push(`${4 > xs[i]}${xs[i] > xs[i + 1]}${xs[i] === xs[i + 1]}${xs[i] !== xs[i + 1]}${xs[i] === ys[i]}`);
  }
  return out.join(" ");
}

function arithmetic(): string {
  const xs = [3, 0, 5];
  const out: string[] = [];
  for (let i = 0; i < 4; i++) {
    out.push(`${xs[i] + 1} ${xs[i + 1] * 2} ${10 - xs[i]} ${xs[i] / 2} ${xs[i] % 2} ${xs[i] + xs[i + 1]} ${xs[i * 2] - 1}`);
  }
  let sum = 0;
  for (let i = 0; i < xs.length + 2; i++) sum += xs[i];
  out.push(`${sum}`);
  let total = 0;
  for (let i = 0; i < xs.length; i++) total += xs[i];
  out.push(`${total}`);
  return out.join("|");
}

function inRange(): string {
  const xs = [4, 8, 15, 16, 23, 42];
  const out: number[] = [];
  for (let i = 1; i < xs.length; i++) out.push(xs[i] - xs[i - 1]);
  for (let i = 0; i < xs.length - 1; i++) out.push(xs[i + 1] * 2 + xs[i]);
  for (let i = 0; i < xs.length; i++) {
    for (let j = i; j < xs.length; j++) out.push(xs[j] - xs[i]);
  }
  const grid = [[1, 2, 3], [4, 5, 6]];
  let s = 0;
  for (let r = 0; r < grid.length; r++) {
    for (let c = 0; c < grid[r].length; c++) {
      s += grid[r][c] * (r + 1);
    }
  }
  out.push(s);
  for (let r = 0; r < grid.length; r++) out.push(grid[r].length);
  return out.join(",");
}

function grids(): string {
  const grid = [[1, 2, 3], [4, 5, 6]];
  const out: string[] = [];
  for (let r = -1; r <= 2; r++) {
    for (let c = -1; c <= 3; c++) {
      if (r >= 0 && r < grid.length && grid[r][c] > 2) out.push(`${r}${c}`);
      if (r >= 0 && r < 2 && grid[r][c] === 5) out.push(`e${r}${c}`);
      if (r >= 0 && r < 2) out.push(`${grid[r][c] + 1}`);
    }
  }
  const first = grid[0].length;
  out.push(`${first} ${grid[1].map((x) => x * 2).join("+")}`);
  return out.join(" ");
}

function strings(): string {
  const names = ["ann", "bob"];
  const out: string[] = [];
  for (let i = 0; i < 4; i++) {
    out.push(`${names[i] === "bob"}${names[i] !== "bob"}${names[i] === names[i + 1]}${names[i] === undefined}${names[i] !== undefined}${names[i] ?? "-"}`);
  }
  return out.join(" ");
}

function writes(): string {
  const xs = [1, 2, 3];
  for (let i = 0; i < xs.length; i++) xs[i] = xs[i] * 2;
  for (let i = 1; i < xs.length; i++) xs[i] += xs[i - 1];
  xs[0]++;
  xs[1] -= 1;
  const counts: number[] = [0, 0, 0];
  for (const k of [0, 2, 2, 1, 2]) counts[k] += 1;
  return `${xs.join(",")} ${counts.join(",")}`;
}

export function main(cli: Cli): Exit {
  const lines = [truthiness(), compare(), arithmetic(), inRange(), grids(), strings(), writes()];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
