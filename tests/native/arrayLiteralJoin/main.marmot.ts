type R = { n: int; s: string };

// An array literal of record literals and values of the record type `R` is an `R[]` (a record
// literal fits in `R`), so its elements can be spread and passed where `R` is wanted.
function bump(rs: R[]): R[] {
  return rs.map((x) => ({ ...x, n: x.n + 1 }));
}

function label(r: R): string {
  return `${r.s}${r.n}`;
}

export function main(cli: Cli): Exit {
  const p: R = { n: 5, s: "z" };
  const a = [{ n: 1, s: "x" }, p];
  const b = [...[{ n: 2, s: "é" }], p, { n: 3, s: "한" }];
  const words = ["a", "b"];
  const out = [bump(a).map((r) => label(r)).join(","), bump(b).map((r) => label(r)).join(","), a.map((r) => label(r)).join(","), words.join("")];
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}
