// toString(radix), toPrecision, toExponential, isNaN / isFinite: the same text as Node
export function main(cli: Cli): Exit {
  const xs = [0, 1, -1, 0.5, 0.1, 1.5, 2.5, 123.456, -123.456, 1e21, 1e-7, 1.5e-10, 1.2345678901234568e20, 255, 0.000001234,
    99.99, 9.995, 1 / 3, 2 / 3, 5e-324, 1.7976931348623157e308, Infinity, -Infinity, NaN, 4294967296.5, 0.30000000000000004];
  let out = "";
  for (const x of xs) {
    out += `${x}: `;
    for (const p of [1, 2, 3, 5, 10, 21]) out += `${x.toPrecision(p)} `;
    out += "| ";
    for (const d of [0, 1, 2, 5, 20]) out += `${x.toExponential(d)} `;
    out += `${x.toExponential()} ${x.toPrecision()} | `;
    for (const r of [2, 3, 8, 16, 36]) {
      if (Math.abs(x) >= 9007199254740992 && r !== 2 && r !== 8 && r !== 16) continue;
      out += `${x.toString(r)} `;
    }
    out += `| ${isNaN(x)} ${isFinite(x)}\n`;
  }
  for (const n of [0, 1, 7, 255, 1000, -255, 9007199254740991, 123456789]) {
    out += `${n.toString(2)} ${n.toString(16)} ${n.toString(36)} ${n.toString(10)}\n`;
  }
  return { code: 0, stdout: out, stderr: "" };
}
