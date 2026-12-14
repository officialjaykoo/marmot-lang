enum Dir {
  Up = "UP",
  Down = "DOWN",
}

enum Level {
  Low,
  Mid,
  High = 10,
  Top,
}

interface Named {
  name: string;
}

interface Pet extends Named {
  legs: number;
  sound?: string;
}

type Pair = [string, number];

function flip(d: Dir): Dir {
  switch (d) {
    case Dir.Up:
      return Dir.Down;
    case Dir.Down:
      return Dir.Up;
  }
}

function swap(p: Pair): [number, string] {
  return [p[1], p[0]];
}

function describe(n: Named): string {
  return n.name;
}

export function main(cli: Cli): Exit {
  const pets: Pet[] = [{ name: "cat", legs: 4, sound: "meow" }, { name: "fish", legs: 0 }];
  const pairs: Pair[] = [["a", 1], ["b", 2]];
  let total = 0;
  for (const p of pairs) {
    total += p[1];
  }
  const s = swap(pairs[1] ?? ["z", 0]);
  const cat: Pet = { name: "cat", legs: 4 };
  const wide = cat as Named;
  const lines = [
    `${Dir.Up} ${flip(Dir.Up)} ${Level.Low} ${Level.Mid} ${Level.High} ${Level.Top}`,
    `${Level.Top > Level.High} ${total} ${s[0]} ${s[1]}`,
    pets.map((p) => `${describe(p)}:${p.legs}:${p.sound ?? "-"}`).join(","),
    `${wide.name}`,
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
