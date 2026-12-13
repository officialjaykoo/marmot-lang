function avg(total: int, n: int): int {
  return intDiv(total, n);
}

export function main(): int {
  let n = 3;
  let acc = 0;
  for (let i = 0; i < 4; i++) {
    acc += avg(30, n);
    n -= 1;
  }
  return acc;
}
