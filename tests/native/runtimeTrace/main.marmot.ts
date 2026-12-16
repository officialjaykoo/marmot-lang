// Run-time stops and uncaught exceptions print the call chain (`at function (file:line:col)`)
// and the values that caused the stop.
class Account {
  balance: int;
  constructor(balance: int) {
    this.balance = balance;
  }
  split(parts: int): int {
    return intDiv(this.balance, parts);
  }
}

class LimitError extends Error {
  limit: int;
  constructor(message: string, limit: int) {
    super(message);
    this.limit = limit;
  }
}

function check(n: int, limit: int): int {
  if (n > limit) {
    throw new LimitError(`${n} is over the limit ${limit}`, limit);
  }
  return n;
}

function total(xs: int[], limit: int): int {
  let t = 0;
  for (const x of xs) {
    t += check(x, limit);
  }
  return t;
}

function deep(n: int, acc: int): int {
  if (n <= 0) {
    return intDiv(acc, n);
  }
  return deep(n - 1, acc + n);
}

function row(grid: int[][], i: int): int {
  return grid[i].length;
}

export function main(cli: Cli): Exit {
  const which = unwrapOr(cli.args[0], "");
  let r = 0;
  if (which === "method") {
    r = new Account(100).split(0);
  } else if (which === "throw") {
    r = total([1, 2, 30, 4], 10);
  } else if (which === "deep") {
    r = deep(12, 0);
  } else if (which === "closure") {
    const f = (k: int): int => intDiv(100, k - k);
    r = f(3);
  } else if (which === "row") {
    r = row([[1], [2]], 5);
  } else if (which === "caught") {
    try {
      r = total([50], 10);
    } catch (e) {
      r = e.message.length;
    }
  }
  return { code: 0, stdout: `${r}\n`, stderr: "" };
}
