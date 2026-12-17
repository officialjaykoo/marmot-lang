// Substrings that point into their parent (zero-copy views in marmot): slice, substring, trim,
// split, parts of views, views of long and non-ASCII text, views kept after the parent changes
// or goes away, views as map keys and in comparisons, `+=` on a view. Output equals Node's.
// (No character past U+FFFF here: a cut through one stops the program, see tests/native/loneSurrogate.)
function digest(parts: string[]): string {
  let n = 0;
  let cp = 0;
  for (const p of parts) {
    n += p.length;
    cp = (cp * 31 + (p.codePointAt(0) ?? 7) + p.length) % 1000003;
  }
  return `${parts.length} ${n} ${cp}`;
}

function get(xs: string[], i: number): string {
  return xs[i] ?? "";
}

function make(unit: string, count: number): string {
  const lines: string[] = [];
  for (let i = 0; i < count; i++) lines.push(`${unit} ${i} ${unit.length}`);
  return lines.join("\n");
}

export function main(cli: Cli): Exit {
  const out: string[] = [];
  for (const unit of ["abcdefghijklmnopqrstuvwxyz", "가나다라마바사아자차카타파하 abc", "abçé-델타 ".repeat(6)]) {
    const text = make(unit, 40);
    const lines = text.split("\n");
    out.push(`lines ${digest(lines)}`);
    // views of views
    const l = get(lines, 7);
    const a = l.slice(4);
    const b = a.slice(1, a.length - 1);
    const c = b.substring(3, 30);
    out.push(`${a.length} ${b.length} ${c.length} ${c === l.slice(6, l.length - 1).slice(0, c.length)}`);
    out.push(`${a} | ${b} | ${c}`);
    // the parent changes: views keep the old text
    let parent = text;
    const view = parent.slice(5, 60);
    parent += "tail";
    parent = parent.toUpperCase();
    out.push(`${view} ${view.length} ${parent.length}`);
    // `+=` on a view and on its parent
    let v2 = text.slice(10, 70);
    v2 += "!";
    v2 += v2;
    out.push(`${v2.length} ${v2.indexOf("!")} ${v2.lastIndexOf("!")}`);
    // trims
    const padded = "  \t " + text.slice(0, 50) + " \n  ";
    const t = padded.trim();
    out.push(`${t.length} ${padded.trimStart().length} ${padded.trimEnd().length} ${t === text.slice(0, 50)}`);
    // search and position functions on views
    const w = text.slice(4, 200);
    out.push(`${w.indexOf("1")} ${w.lastIndexOf("1")} ${w.includes("2 ")} ${w.startsWith(w.slice(0, 5))} ${w.endsWith(w.slice(-5))}`);
    let cps = 0;
    for (let i = 0; i < w.length; i++) cps = (cps * 7 + (w.codePointAt(i) ?? 0)) % 100003;
    out.push(`${cps} ${w.at(3)} ${w.charAt(4)} ${w.at(-1)}`);
    // map keys and comparisons
    const m = new Map<string, number>();
    for (const line of lines) m.set(line.slice(0, 20), (m.get(line.slice(0, 20)) ?? 0) + 1);
    out.push(`${m.size} ${m.get(get(lines, 3).slice(0, 20))}`);
    out.push(`${get(lines, 2) < get(lines, 3)} ${get(lines, 5) === get(text.split("\n"), 5)} ${get(lines, 1) + get(lines, 2) === get(lines, 1).concat(get(lines, 2))}`);
    // the same view twice and the whole text (a cut inside a character past U+FFFF would stop the program, so the tail starts after a line break)
    out.push(`${text.slice(0) === text} ${text.slice(0, text.length) === text} ${text.slice(5, 5) === ""} ${text.slice(text.lastIndexOf("\n", text.length - 31) + 1).length}`);
    // JSON and arrays of views
    out.push(JSON.stringify(lines.slice(0, 2).map((x) => x.slice(1, 25))));
    const arr = lines.map((x) => x.slice(-12)).sort();
    out.push(`${arr[0]} ${arr[arr.length - 1]}`);
  }
  // split shapes
  const s = "a,bb,,cccccccccccccccccccc,,dddddddddddddddddddd,";
  out.push(JSON.stringify(s.split(",")));
  out.push(JSON.stringify("".split(",")));
  out.push(JSON.stringify("no separators in this string at all".split(",")));
  out.push(JSON.stringify("ab가😀".replace("😀", "x").split("")));
  out.push(JSON.stringify("one--two--three----four--".split("--")));
  // a long text: slices of big parents (copied or viewed, same result)
  const big = "word ".repeat(40000) + "end";
  const bw = big.split(" ");
  out.push(`${bw.length} ${bw[39999]} ${bw[40000]} ${big.slice(100000, 100020)} ${big.slice(5, 199990).length} ${big.trim().length}`);
  const kor = "가나다 라마바 ".repeat(30000);
  const kw = kor.split(" ");
  out.push(`${kw.length} ${kw[1]} ${kor.slice(1000, 1030)} ${kor.slice(1000, 1030).length} ${kor.slice(70001).length} ${kor.substring(500, 90000).indexOf("마바")}`);
  // views kept alive while the parent goes out of scope
  const keep: string[] = [];
  for (let i = 0; i < 5; i++) {
    const tmp = ("x".repeat(30) + i + "y".repeat(30)).repeat(3);
    keep.push(tmp.slice(10, 90));
  }
  out.push(keep.join("|"));
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
