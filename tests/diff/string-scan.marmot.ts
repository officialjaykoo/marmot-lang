// Scan loops over text with 1-, 2-, 3- and 4-byte characters: indexOf / lastIndexOf / includes /
// startsWith / endsWith with positions, lengths kept up to date through appends, and slices of
// short and long strings. Positions are UTF-16 units, as in Node.
function scan(text: string, pat: string): string {
  let hits = 0;
  let sum = 0;
  let at = text.indexOf(pat, 0);
  while (at >= 0) {
    hits++;
    sum += at;
    at = text.indexOf(pat, at + 1);
  }
  let back = 0;
  let last = text.lastIndexOf(pat, text.length);
  while (last >= 0) {
    back += last;
    last = last === 0 ? -1 : text.lastIndexOf(pat, last - 1);
  }
  let sw = 0;
  let ew = 0;
  let inc = 0;
  for (let i = 0; i <= text.length; i += 7) {
    if (text.startsWith(pat, i)) sw++;
    if (text.endsWith(pat, i)) ew++;
    if (text.includes(pat, i)) inc++;
  }
  return `${pat} ${hits} ${sum} ${back} ${sw} ${ew} ${inc}`;
}

export function main(cli: Cli): Exit {
  const unit = "ab가나😀é-델타 ";
  const short = unit.repeat(4);
  const long = unit.repeat(300);
  const out: string[] = [];
  for (const text of [short, long, "plain ascii text ".repeat(40)]) {
    out.push(`${text.length} ${text.slice(3, 40).length} ${text.substring(40, 3).length}`);
    for (const pat of ["가", "😀é", "델타", "-", "ab", "zz"]) out.push(scan(text, pat));
  }
  // a string that grows: its length is kept right after every append, ASCII or not
  let s = "";
  let lens = "";
  for (let i = 0; i < 40; i++) {
    s += i % 3 === 0 ? "가" : i % 3 === 1 ? "x" : "😀";
    if (i % 9 === 0) lens += `${s.length},`;
  }
  out.push(`${lens} ${s.length} ${s.indexOf("😀", 5)} ${s.slice(2, 9)}`);
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
