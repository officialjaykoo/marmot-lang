// list.sortByKey: stable, the key is computed once per element.
type Row = { id: number; name: string; group: string };

export function main(cli: Cli): Exit {
  const rows: Row[] = [
    { id: 3, name: "c", group: "b" },
    { id: 1, name: "a", group: "b" },
    { id: 2, name: "b", group: "a" },
    { id: 4, name: "d", group: "a" },
    { id: 5, name: "e", group: "b" },
  ];
  const byId = list.sortByKey(rows, (r) => r.id);
  const byGroup = list.sortByKey(rows, (r) => r.group);
  const keyed = list.sortByKey(rows, (r) => r.id * -1);
  const words = list.sortByKey(["pear", "fig", "apple", "kiwi", "plum"], (w) => w.length);
  const emoji = list.sortByKey(["\u{1F600}", "\uE000", "a"], (w) => w);
  const none = list.sortByKey([] as number[], (n) => n);
  const lines = [
    `id ${byId.map((r) => r.name).join("")}`,
    `group ${byGroup.map((r) => r.name).join("")}`,
    `neg ${keyed.map((r) => r.name).join("")}`,
    `words ${words.join(",")}`,
    `utf16 ${emoji.map((w) => `${unwrapOr(w.codePointAt(0), 0)}`).join(",")}`,
    `none ${none.length} rows ${rows.map((r) => r.name).join("")}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
