// String work on ASCII text and on Korean text: where do the TS-exact (UTF-16) functions cost
// time? Each stage prints its own milliseconds (the work is checked by the sums, not by time).
function corpus(korean: boolean, n: int): string {
  const lines: string[] = [];
  for (let i = 0; i < n; i++) {
    lines.push(korean ? `줄 ${i} 알파 베타 감마 델타 ${i % 97}` : `line ${i} alpha beta gamma delta ${i % 97}`);
  }
  return lines.join("\n");
}

function run(clock: Clock, name: string, korean: boolean): string[] {
  const out: string[] = [];
  const n = 300000;
  const text = corpus(korean, n);
  const pat = korean ? "델타" : "delta";
  let t = clock.nowMs();
  // 1. split lines, sum their lengths
  const lines = text.split("\n");
  let total = 0;
  for (const line of lines) total += line.length;
  out.push(`${name} splitLen ${total} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 2. every occurrence of a word, by indexOf
  let hits = 0;
  let at = text.indexOf(pat, 0);
  while (at >= 0) {
    hits++;
    at = text.indexOf(pat, at + 1);
  }
  out.push(`${name} indexOf ${hits} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 3. each character in turn
  let sum = 0;
  for (let i = 0; i < text.length; i++) sum = (sum + (text.codePointAt(i) ?? 0)) % 1000003;
  out.push(`${name} codePointAt ${sum} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 4. a slice of every line
  let sl = 0;
  for (const line of lines) sl += line.slice(2, 10).length;
  out.push(`${name} slice ${sl} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 5. startsWith / includes on every line
  let sw = 0;
  for (const line of lines) {
    if (line.startsWith(korean ? "줄 1" : "line 1")) sw++;
    if (line.includes(pat)) sw++;
  }
  out.push(`${name} startsIncl ${sw} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 6. upper case of every line
  let up = 0;
  for (const line of lines) up += line.toUpperCase().length;
  out.push(`${name} toUpper ${up} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  return out;
}

export function main(cli: Cli, clock: Clock): Exit {
  const out = [...run(clock, "ascii", false), ...run(clock, "korean", true)];
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
