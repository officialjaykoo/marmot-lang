// wrapAdd / wrapMul: 64-bit wrapping arithmetic (Rust wrapping_add / wrapping_mul).
export function main(cli: Cli): Exit {
  const a = wrapMul(3037000500, 3037000500);
  const b = wrapMul(wrapMul(4294967296, 4294967296), 5);
  const c = wrapAdd(wrapMul(3037000500, 3037000500), wrapMul(3037000500, 3037000500));
  const lines = [
    `small ${wrapAdd(2, 3)} ${wrapMul(-4, 5)} ${wrapAdd(-7, 7)}`,
    `wrapped ${a < 0} ${b} ${c > 0}`,
    `ring ${wrapAdd(a, wrapMul(a, -1))}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
