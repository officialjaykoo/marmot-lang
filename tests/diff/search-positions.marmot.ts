// indexOf / lastIndexOf / includes / startsWith / endsWith with a position argument,
// on strings (UTF-16 positions) and arrays: the same results as Node
export function main(cli: Cli): Exit {
  const words = ["banana", "", "a", "héllo wörld", "ab😀cd😀"];
  const needles = ["a", "an", "", "ö", "😀", "zz", "d"];
  const positions = [-5, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 100];
  let out = "";
  for (const w of words) {
    for (const n of needles) {
      let line = `[${w}|${n}]`;
      for (const p of positions) {
        line += ` ${w.indexOf(n, p)},${w.lastIndexOf(n, p)},${w.includes(n, p)},${w.startsWith(n, p)},${w.endsWith(n, p)}`;
      }
      out += `${line} ${w.indexOf(n)} ${w.lastIndexOf(n)} ${w.includes(n)} ${w.startsWith(n)} ${w.endsWith(n)}\n`;
    }
  }
  const xs = [3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5];
  const ss = ["a", "b", "a", "c"];
  const fs = [1.5, NaN, 2.5, 1.5, 0, -0];
  for (const p of [-20, -11, -3, -1, 0, 1, 3, 4, 10, 11, 12, 99]) {
    out += `${p}: ${xs.indexOf(1, p)} ${xs.lastIndexOf(1, p)} ${xs.includes(1, p)} ${xs.indexOf(5, p)} ${xs.lastIndexOf(5, p)} `;
    out += `${ss.indexOf("a", p)} ${ss.lastIndexOf("a", p)} ${ss.includes("c", p)} `;
    out += `${fs.indexOf(1.5, p)} ${fs.lastIndexOf(1.5, p)} ${fs.includes(NaN, p)} ${fs.indexOf(NaN, p)} ${fs.includes(0, p)}\n`;
  }
  const empty: number[] = [];
  out += `${empty.indexOf(1, 0)} ${empty.lastIndexOf(1, 0)} ${empty.lastIndexOf(1)} ${empty.includes(1, -1)}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
