// Loops that only push one literal (the compiler makes each one a fill): a 20M-element boolean[]
// and a 5M-element number[] of zeros.
export function main(cli: Cli): Exit {
  const n = 20000000;
  const flags: boolean[] = [];
  for (let i = 0; i <= n; i++) flags.push(true);
  const zs: number[] = [];
  for (let i = 0; i < 5000000; i++) zs.push(0);
  return { code: 0, stdout: `${flags.length} ${zs.length}\n`, stderr: "" };
}
