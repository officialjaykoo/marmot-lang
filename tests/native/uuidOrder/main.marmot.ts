export function main(cli: Cli, rand: Rand, clock: Clock): Exit {
  let ids: string[] = [];
  for (let i = 0; i < 200; i++) {
    ids = [...ids, rand.uuidV7(clock)];
  }
  const sorted = ids.toSorted((a, b) => str.cmp(a, b));
  const inOrder = equals(sorted, ids);
  let seen: Map<string, boolean> = map.empty();
  for (const x of ids) {
    seen = map.set(seen, x, true);
  }
  const v7 = ids.every((x) => x.length === 36 && x.charAt(14) === "7");
  const v4 = crypto.randomUUID();
  return {
    code: 0,
    stdout: `${inOrder} ${seen.size} ${v7} ${v4.length} ${v4.charAt(14)} ${v4 !== crypto.randomUUID()}\n`,
    stderr: "",
  };
}
