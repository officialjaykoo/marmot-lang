export function g1(xs: number[]): number { return xs.length > 0 ? xs[0] : 0; }
export function g2(xs: number[]): number { if (xs.length === 0) { return 0; } return xs[0]; }
export function g3(xs: number[]): number { if (xs.length > 1) { return xs[1]; } return 0; }
export function g4(xs: number[], i: int): number { if (i >= 0 && i < xs.length) { return xs[i]; } return 0; }
export function g5(xs: number[]): number { return xs.length === 0 ? 0 : xs[0]; }
export function g6(xs: number[]): number { if (xs.length === 0) { return 0; } return xs[xs.length - 1]; }
export function g7(xs: string[]): string { return xs.length ? xs[0] : ""; }
export function g8(xs: number[], i: int): number { if (i < 0 || i >= xs.length) { return 0; } return xs[i]; }

export function main(cli: Cli): Exit { return { code: 0, stdout: `${g1([5])}${g2([])}${g3([1,2])}${g4([4,5],1)}${g4([4,5],-1)}${g5([])}${g6([1,2,3])}${g7(["a"])}${g7([])}${g8([7],0)}${g8([7],3)}\n`, stderr: "" }; }
