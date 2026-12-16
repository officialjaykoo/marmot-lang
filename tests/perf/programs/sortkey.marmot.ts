type Item = { id: int; key: int; name: string };

export function main(cli: Cli): Exit {
  const items: Item[] = [];
  for (let i = 0; i < 300000; i++) {
    items.push({ id: i, key: (i * 7919) % 1000003, name: `n${i}` });
  }
  const sorted = list.sortByKey(items, (x) => x.key);
  let h = 0;
  for (let i = 0; i < sorted.length; i += 1000) h += sorted[i]?.id ?? 0;
  return { code: 0, stdout: `${sorted[0]?.id ?? -1} ${sorted[299999]?.id ?? -1} ${h}\n`, stderr: "" };
}
