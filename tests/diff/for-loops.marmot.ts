// General C-style `for`: any init, test and update expressions; `continue` runs the update.
function collect(): string {
  const out: string[] = [];
  for (let i = 0; i <= 5; i++) out.push(`a${i}`);
  for (let i = 5; i > 0; i--) out.push(`b${i}`);
  for (let i = 5; i >= 0; i -= 2) out.push(`c${i}`);
  for (let i = 0; i < 10; i += 3) out.push(`d${i}`);
  for (let i = 1; i < 100; i *= 2) out.push(`e${i}`);
  for (let i = 64; i >= 1; i /= 2) out.push(`f${i}`);
  for (let i = 0; i < 10; i = i + 4) out.push(`g${i}`);
  for (let i = 0, j = 10; i < j; i++, j--) out.push(`h${i}${j}`);
  for (let i = 0.5; i < 3; i += 0.75) out.push(`k${i}`);
  for (let i = 1; i < 30; i += i) out.push(`l${i}`);
  let q = 0;
  for (q = 3; q < 6; ++q) out.push(`m${q}`);
  out.push(`q${q}`);
  for (let i = 0; i < 12; i++) {
    if (i % 2 === 0) continue;
    if (i > 8) break;
    out.push(`n${i}`);
  }
  for (let i = 0; i < 3; i++) {
    for (let j = i; j <= 3; j++) {
      if (j === 2) continue;
      out.push(`o${i}${j}`);
    }
  }
  for (let i = 10; i > 0; i -= 3) {
    switch (i) {
      case 7:
        continue;
      default:
        out.push(`p${i}`);
    }
  }
  let w = 0;
  for (;;) {
    w++;
    if (w > 3) break;
  }
  out.push(`w${w}`);
  const xs = [1, 2, 3];
  for (let i = 0; i < xs.length; i++) {
    if (i === 0) xs.push(9);
    out.push(`r${i}${xs.length}`);
  }
  for (let i = 0; i < 3; i++) {
    i += 1;
    out.push(`s${i}`);
  }
  for (let i = 0; i < 3; i++) {
    const f = (k: number): number => k + i;
    out.push(`t${f(10)}`);
  }
  return out.join(" ");
}

function sum(n: number): number {
  let s = 0;
  for (let i = n; i >= 1; i--) {
    s += i;
  }
  return s;
}

export function main(cli: Cli): Exit {
  const lines = [collect(), `${sum(10)}`];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
