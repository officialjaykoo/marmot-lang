// A loop that only pushes one literal is one fill; the result is what the loop gives.
export function main(cli: Cli): Exit {
  const n = 7;
  const flags: boolean[] = [];
  for (let i = 0; i <= n; i++) flags.push(true);
  const none: number[] = [];
  for (let i = 0; i < 0; i++) none.push(1);
  for (let i = 5; i < 2; i++) none.push(2);
  const zeros: number[] = [9];
  for (let i = 2; i < n; i++) zeros.push(0);
  const halves: number[] = [];
  for (let i = 0; i < 3; i++) halves.push(0.5);
  const off: boolean[] = [true];
  for (let i = 3; i < n + 1; i++) off.push(false);
  // the original is untouched when another name holds the same value
  const base: number[] = [1, 2];
  const grown = base.slice();
  const copy = base;
  for (let i = 0; i < 2; i++) grown.push(3);
  const lines = [
    `flags ${flags.length} ${flags.filter((x) => x).length}`,
    `none ${none.length}`,
    `zeros ${zeros.join()}`,
    `halves ${halves.join()}`,
    `off ${off.join()}`,
    `base ${base.join()} copy ${copy.join()}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
