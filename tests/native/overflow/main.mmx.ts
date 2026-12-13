function grow(n: int): int {
  let x = 1;
  for (let i = 0; i < n; i++) {
    x = x * 3;
  }
  return x;
}

export function main(): int {
  return grow(40);
}
