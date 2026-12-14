import { io, j, so } from "./h.marmot.ts";

type Item = { name: string; qty: int };

// Cases follow test262 built-ins/Array/prototype/* (non-mutating methods only).
export function main(cli: Cli): Exit {
  const xs = [3, 1, 4, 1, 5];
  const e: int[] = [];
  const words = ["pear", "Apple", "fig", "apple", "Äpfel", "😀", "z"];
  const rows: int[][] = [[1, 2], [], [3]];
  const items: Item[] = [
    { name: "a", qty: 2 },
    { name: "b", qty: 0 },
    { name: "c", qty: 5 },
  ];
  const lines: string[] = [
    `join ${j(xs)}|${xs.map((x) => `${x}`).join("")}|${xs.map((x) => `${x}`).join(" - ")}|${j(e)}|${words.join()}`,
    `slice ${j(xs.slice(1, 3))}|${j(xs.slice(-2))}|${j(xs.slice(3, 1))}|${j(xs.slice(-99))}|${j(xs.slice(2, 99))}`,
    `at ${io(xs.at(0))} ${io(xs.at(-1))} ${io(xs.at(5))} ${io(xs.at(-6))} ${io(e.at(0))}`,
    `indexOf ${xs.indexOf(1)} ${xs.lastIndexOf(1)} ${xs.indexOf(9)} ${words.indexOf("fig")} ${words.lastIndexOf("nope")}`,
    `includes ${xs.includes(5)} ${xs.includes(0)} ${words.includes("😀")}`,
    `find ${io(xs.find((x) => x > 3))} ${io(xs.find((x) => x > 9))} ${io(xs.findLast((x) => x < 4))} ${xs.findIndex((x) => x === 1)} ${xs.findLastIndex((x) => x === 1)} ${xs.findIndex((x) => x > 9)}`,
    `findIndexArg ${xs.findIndex((x, i) => i > 2 && x > 1)} ${xs.findLastIndex((x, i) => i < 2)}`,
    `reduce ${xs.reduce((acc, x) => acc + x, 0)} ${xs.reduce((acc, x, i) => `${acc}${x}@${i},`, ">")} ${xs.reduceRight((acc, x) => `${acc}${x}`, "")} ${e.reduce((acc, x) => acc + x, 7)}`,
    `some ${xs.some((x) => x > 4)} ${xs.every((x) => x > 0)} ${e.some((x) => x > 0)} ${e.every((x) => x > 0)}`,
    `map ${j(xs.map((x, i) => x * i))} ${j(xs.filter((x, i) => i % 2 === 0))}`,
    `concat ${j(xs.concat())}|${j(xs.concat([9], e, [8, 7]))}|${e.concat(e).length}`,
    `flat ${j(rows.flat())} ${rows.flat().length} ${j(xs.flatMap((x) => [x, x * 10]))} ${j(xs.flatMap((x) => (x > 2 ? [x] : e)))}`,
    `toReversed ${j(xs.toReversed())} ${j(xs)} ${e.toReversed().length}`,
    `toSorted ${words.toSorted().join()} ${j(xs.toSorted((a, b) => a - b))} ${j(xs.toSorted((a, b) => b - a))} ${j(xs)}`,
    `stable ${items.toSorted((a, b) => (a.qty > 0 ? 1 : 0) - (b.qty > 0 ? 1 : 0)).map((i) => i.name).join()}`,
    `toSpliced ${j(xs.toSpliced(1, 2))}|${j(xs.toSpliced(1, 0, 9, 9))}|${j(xs.toSpliced(-1, 1))}|${j(xs.toSpliced(2))}|${j(xs.toSpliced(9, 1, 7))}|${j(xs.toSpliced(-99, 1))}|${j(xs.toSpliced(1, -3, 0))}`,
    `with ${j(xs.with(0, 9))}|${j(xs.with(-1, 9))}|${j(xs)}`,
    `words ${so(words.at(-2))} ${so(words.find((w) => w.length > 4))} ${j(words.map((w) => w.length))}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
