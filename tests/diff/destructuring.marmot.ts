type P = { name: string; age: number; tags: string[] };

function show({ name, age }: P): string {
  return `${name}/${age}`;
}

function split(s: string): [string, string] {
  const i = s.indexOf("=");
  return [s.slice(0, i), s.slice(i + 1)];
}

export function main(cli: Cli): Exit {
  const p: P = { name: "ann", age: 30, tags: ["x", "y"] };
  const { name, tags } = p;
  const [k, v] = split("a=b");
  const [first, second = "none"] = tags;
  const ps: P[] = [p, { name: "bo", age: 5, tags: [] }];
  let names = "";
  for (const { name: n, age } of ps) {
    names += `${n}:${age} `;
  }
  let a = 1;
  let b = 2;
  [a, b] = [b, a];
  const pairs: [string, number][] = [["x", 1], ["y", 2.5]];
  let joined = "";
  for (const [key, val] of pairs) joined += `${key}=${val};`;
  const lines = [
    show(p),
    `${name} ${tags.length} ${k} ${v} ${first ?? "?"} ${second}`,
    names,
    ps.map(({ age }) => age * 2).join(","),
    `${a} ${b}`,
    joined,
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
