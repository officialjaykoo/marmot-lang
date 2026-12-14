// while, do...while and while (true) run exactly as in TS. The checker shows most of these
// loops end (a decreasing value); the Collatz loop it cannot, which is only a warning.
type Cmd = "add" | "skip" | "stop";

// while: the measure `n - i` is guessed from the condition
function sumTo(n: int): int {
  let i = 0;
  let total = 0;
  while (i < n) {
    i++;
    total += i;
  }
  return total;
}

// do...while: the body runs at least once; `continue` goes to the condition
function digits(n: int): string[] {
  const out: string[] = [];
  let x = n;
  do {
    out.push(`${x % 10}`);
    x = intDiv(x, 10);
    if (x === 7) {
      continue;
    }
  } while (x > 0);
  return out;
}

// while (true) with break; a `break` inside a switch only ends the case
function run(cmds: Cmd[]): string {
  let i = 0;
  let log = "";
  while (true) {
    if (i >= cmds.length) {
      break;
    }
    const c = unwrapOr(cmds[i], "stop");
    i++;
    switch (c) {
      case "add":
        log = `${log}+`;
        break;
      case "skip":
        continue;
      case "stop":
        return `${log}!`;
    }
    log = `${log}.`;
  }
  return log;
}

// nested loops with continue, strings held across rounds
function grid(rows: int, cols: int): string {
  let r = 0;
  const lines: string[] = [];
  while (r < rows) {
    r++;
    if (r === 2) {
      continue;
    }
    let c = 0;
    let line = "";
    while (c < cols) {
      c++;
      if (c % 2 === 0) {
        continue;
      }
      line = `${line}${r}${c} `;
    }
    lines.push(line.trim());
  }
  return lines.join("|");
}

// a worklist: a local array changed in the loop (pop shortens it, push grows it)
function flatten(start: int[]): int[] {
  const work = [...start];
  const out: int[] = [];
  while (work.length > 0) {
    const top = work.pop();
    if (top.kind === "some") {
      out.push(top.value * 10);
    }
  }
  return out;
}

// the measure written out: a binary search
function search(xs: int[], want: int): int {
  let lo = 0;
  let hi = xs.length;
  while (lo < hi) {
    decreases(hi - lo);
    const mid = lo + intDiv(hi - lo, 2);
    const x = unwrapOr(xs[mid], 0);
    if (x === want) {
      return mid;
    }
    if (x < want) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return -1;
}

// do...while with break, and a string built across rounds
function pad(s: string, width: int): string {
  let out = s;
  let left = width - s.length;
  do {
    if (left <= 0) {
      break;
    }
    out = `.${out}`;
    left--;
  } while (left > 0);
  return out;
}

// an array read only by the condition
function count(xs: string[]): int {
  let k = 0;
  while (k < xs.length) {
    k++;
  }
  return k;
}

// not shown to end (no one knows that it does for every n): a warning, the program builds
function collatz(n: int): int {
  let x = n;
  let steps = 0;
  while (x !== 1) {
    x = x % 2 === 0 ? intDiv(x, 2) : 3 * x + 1;
    steps++;
  }
  return steps;
}

export function main(cli: Cli): Exit {
  const lines = [
    `${sumTo(4)} ${sumTo(0)}`,
    digits(1730).join(","),
    `${run(["add", "skip", "add"])} ${run(["add", "stop", "add"])} ${run([])}`,
    grid(3, 4),
    flatten([1, 2, 3]).map((x) => `${x}`).join(","),
    `${search([1, 3, 5, 7, 9], 7)} ${search([1, 3, 5], 4)} ${search([], 1)}`,
    `${pad("ab", 5)} ${pad("abc", 2)} ${count(["a", "b"])}`,
    `${collatz(27)}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
