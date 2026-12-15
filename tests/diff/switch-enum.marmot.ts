// marmot: TS syntax, no async/Promise/npm
// Numeric switch, enum reverse lookup and `+` with numbers, booleans and missing values.

enum Level { Low, Mid, High = 10, Top }
enum Code { A = 1, B = 1, C = 2 }
enum Dir { Up = "UP", Down = "DOWN" }

function size(n: number): string {
  switch (n) {
    case 0:
      return "none";
    case 1:
      return "one";
    case 2:
    case 3:
      return "few";
    case -1:
      return "minus";
    case 2.5:
      return "half";
    default:
      return "many";
  }
}

function score(l: Level): number {
  let s = 0;
  switch (l) {
    case Level.Low:
      s += 1;
      break;
    case Level.Mid:
      s += 2;
      break;
    case Level.High:
      s += 10;
      break;
    default:
      s = -1;
  }
  return s;
}

function count(xs: number[]): number {
  let t = 0;
  for (const x of xs) {
    switch (x % 3) {
      case 0:
        t += 100;
        break;
      case 1:
        continue;
      default:
        t += 1;
    }
    t += 1000;
  }
  return t;
}

function dir(d: Dir): string {
  switch (d) {
    case Dir.Up:
      return "north";
    case Dir.Down:
      return "south";
  }
}

function levelName(n: number): string {
  return Level[n] ?? "?";
}

export function main(cli: Cli): Exit {
  const out: string[] = [];
  out.push([0, 1, 2, 3, -1, 2.5, 7, NaN, -0].map((n) => size(n)).join(" "));
  out.push(`${score(Level.Low)} ${score(Level.Mid)} ${score(Level.High)} ${score(Level.Top)}`);
  out.push(String(count([1, 2, 3, 4, 5, 6])));
  out.push(dir(Dir.Up) + dir(Dir.Down));
  const lv = Level.Top;
  const parts: string[] = [];
  for (const n of [0, 1, 2, 10, 11, 12, -1]) {
    parts.push(levelName(n));
  }
  out.push(parts.join(","));
  out.push("top=" + Level[lv]);
  const one = 1;
  out.push("code " + Code[one] + " " + Code[2] + " " + Code[3]);
  out.push(Level["High"] + 1 + "" + String(Level.Mid) + String(true) + String(-0) + String(1e21));
  const maybe: string | undefined = undefined;
  const nothing: number | null = null;
  const some: number | undefined = 4.5;
  out.push("a" + maybe + "|" + nothing + "|" + some + "|" + true + "|" + 0.1 * 3);
  out.push(1 + 2 + "x" + 1 + 2);
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
