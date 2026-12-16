// Substrings: split into lines and tokens, slices of every size, trim, a parser that eats its
// input with `rest = rest.slice(k)`. Each stage prints "str <name> <checksum> <ms>" (the checksum
// is compared with Go's, the time is the stage's own).
function corpus(n: int): string {
  const lines: string[] = [];
  for (let i = 0; i < n; i++) lines.push(`line ${i} alpha beta gamma delta ${i % 97}`);
  return lines.join("\n");
}

export function main(cli: Cli, clock: Clock): Exit {
  const out: string[] = [];
  const text = corpus(300000);
  const lines = text.split("\n");
  const padded: string[] = [];
  for (const l of lines) padded.push("  \t" + l + "  ");
  let t = clock.nowMs();
  // 1. split into lines, sum the lengths (3 times)
  let total = 0;
  for (let r = 0; r < 3; r++) {
    const ls = text.split("\n");
    for (const l of ls) total += l.length;
  }
  out.push(`str splitLines ${total} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 2. every line into words (tokens are short)
  let words = 0;
  for (let i = 0; i < 100000; i++) {
    const ws = (lines[i] ?? "").split(" ");
    words += ws.length + (ws[6] ?? "").length;
  }
  out.push(`str splitWords ${words} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 3. a short slice (8 characters) of every line (3 times)
  let sl = 0;
  for (let r = 0; r < 3; r++) for (const l of lines) sl += l.slice(2, 10).length;
  out.push(`str sliceShort ${sl} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 4. the tail of every line (about 30 characters) and a test on it (3 times)
  let tl = 0;
  for (let r = 0; r < 3; r++) {
    for (const l of lines) {
      const tail = l.slice(5);
      if (tail.startsWith("1")) tl++;
      tl += tail.length;
    }
  }
  out.push(`str sliceTail ${tl} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 5. trim every padded line (3 times)
  let tr = 0;
  for (let r = 0; r < 3; r++) for (const l of padded) tr += l.trim().length;
  out.push(`str trim ${tr} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 6. the number after "line ": slice up to the next space
  let num = 0;
  for (const l of lines) {
    const e = l.indexOf(" ", 5);
    num += (l.slice(5, e).length + e) % 7;
  }
  out.push(`str field ${num} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 7. a parser that consumes its input: rest = rest.slice(k), 6000 lines of a 200 KB text
  let rest = lines.slice(0, 6000).join("\n");
  let eaten = 0;
  while (rest.length > 0) {
    const k = rest.indexOf("\n");
    if (k < 0) {
      eaten += rest.length;
      break;
    }
    eaten += k;
    rest = rest.slice(k + 1);
  }
  out.push(`str eat ${eaten} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 8. map keys made by slicing (count the first 12 characters of every line)
  const counts = new Map<string, number>();
  for (const l of lines) {
    const k = l.slice(0, 12);
    counts.set(k, (counts.get(k) ?? 0) + 1);
  }
  out.push(`str keys ${counts.size} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  // 9. long lines (about 250 characters): the tail of every line and a test on it (3 times)
  const wide: string[] = [];
  for (let i = 0; i < 60000; i++) wide.push(`${i} ` + "lorem ipsum dolor sit amet ".repeat(9));
  t = clock.nowMs();
  let wl = 0;
  for (let r = 0; r < 3; r++) {
    for (const l of wide) {
      const tail = l.slice(8);
      if (tail.startsWith("o")) wl++;
      wl += tail.length;
    }
  }
  out.push(`str sliceLong ${wl} ${clock.nowMs() - t}`);
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
