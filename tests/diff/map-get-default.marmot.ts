// `m.get(k) ?? literal` on Maps of numbers and booleans, with string, int and float keys
export function main(cli: Cli): Exit {
  let out = "";
  const si = new Map<string, number>();
  si.set("a", 1);
  si.set("b", 0);
  for (const k of ["a", "b", "c", ""]) out += `${si.get(k) ?? 7} `;
  const ii = new Map<number, number>();
  ii.set(3, -4);
  for (let k = 2; k < 5; k++) ii.set(k * 2, (ii.get(k * 2) ?? 10) + 1);
  for (const k of [3, 4, 5, 6, 8]) out += `${ii.get(k) ?? -1} `;
  const fb = new Map<number, boolean>();
  fb.set(0.5, false);
  for (const k of [0.5, 1.5]) out += `${fb.get(k) ?? true} `;
  const ff = new Map<number, number>();
  ff.set(-0, 2.5);
  ff.set(NaN, 3.5);
  out += `${ff.get(0) ?? 0.25} ${ff.get(NaN) ?? 0.25} ${ff.get(1) ?? 0.25}\n`;
  const counts = new Map<string, number>();
  for (const w of "to be or not to be that is".split(" ")) counts.set(w, (counts.get(w) ?? 0) + 1);
  for (const [w, n] of counts) out += `${w}=${n} `;
  out += "\n";
  return { code: 0, stdout: out, stderr: "" };
}
