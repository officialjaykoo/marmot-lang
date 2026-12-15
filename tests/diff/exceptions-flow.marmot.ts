// Exceptions through methods, generic functions with function values, while conditions and ?: branches.

class Account {
  balance: number;
  constructor(balance: number) {
    this.balance = balance;
  }
  withdraw(n: number): number {
    if (n > this.balance) {
      throw new Error(`insufficient: ${n} > ${this.balance}`);
    }
    return this.balance - n;
  }
}

function firstOr<T>(xs: T[], f: (x: T) => boolean): T {
  for (const x of xs) {
    if (f(x)) {
      return x;
    }
  }
  throw new Error("none matched");
}

function risky(n: number): number {
  if (n === 3) {
    throw new Error("three");
  }
  return n;
}

function scan(): string {
  const words: string[] = [];
  let i = 0;
  try {
    while (risky(i) < 10 && i < 5) {
      words.push(`w${i}`);
      i += 1;
    }
  } catch (e) {
    words.push(e.message);
  }
  return words.join(" ");
}

function cond(n: number): string {
  const s = n > 1 ? `${risky(n)}-${risky(n + 1)}` : "small";
  return s;
}

export function main(cli: Cli): Exit {
  const lines: string[] = [];
  const a = new Account(10);
  try {
    lines.push(`${a.withdraw(3)}`);
    lines.push(`${a.withdraw(30)}`);
  } catch (e) {
    lines.push(e.message);
  }
  try {
    lines.push(`${firstOr([1, 2, 3], (x: number): boolean => x > 1)}`);
    lines.push(`${firstOr(["a"], (x: string): boolean => x === "b")}`);
  } catch (e) {
    lines.push(e.message);
  }
  lines.push(scan());
  try {
    lines.push(cond(0));
    lines.push(cond(5));
    lines.push(cond(2));
  } catch (e) {
    lines.push(`cond ${e.message}`);
  }
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
