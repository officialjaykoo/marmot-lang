// `list.binarySearch`, `list.chunks`, `list.windows` (Rust slice names).

function found(r: Result<int, int>): string {
  return r.kind === "ok" ? `found ${r.value}` : `missing ${r.error}`;
}

function rows(xss: string[][]): string {
  return xss.map((xs) => `[${xs.join(",")}]`).join(" ");
}

function nums(xss: int[][]): string {
  return xss.map((xs) => `[${xs.map((x) => `${x}`).join(",")}]`).join(" ");
}

export function main(cli: Cli): Exit {
  const out: string[] = [];
  const xs = [1, 3, 3, 3, 5, 8, 13];
  out.push([0, 1, 3, 4, 5, 13, 14].map((x) => found(list.binarySearch(xs, x))).join(" | "));
  out.push(found(list.binarySearch([] as int[], 1)));
  out.push(found(list.binarySearch([7], 7)));
  out.push(found(list.binarySearch([7], 8)));
  const fs = [-2.5, -0, 0.5, 1.5, 9];
  out.push([-3, -2.5, 0, 0.25, 0.5, 9, 10].map((x) => found(list.binarySearch(fs, x))).join(" | "));
  const ws = ["apple", "fig", "pear", "😀", "￿"];
  out.push(["", "apple", "banana", "pear", "😀", "￿", "zzz"].map((x) => found(list.binarySearch(ws, x))).join(" | "));

  const letters = ["a", "b", "c", "d", "e"];
  out.push(rows(list.chunks(letters, 2)));
  out.push(rows(list.chunks(letters, 5)));
  out.push(rows(list.chunks(letters, 9)));
  out.push(rows(list.chunks(letters, 1)));
  out.push(`${list.chunks([] as string[], 3).length}`);
  out.push(rows(list.windows(letters, 3)));
  out.push(rows(list.windows(letters, 5)));
  out.push(`${list.windows(letters, 6).length} ${list.windows(letters, 1).length}`);
  out.push(nums(list.windows([1, 2, 3, 4], 2)));
  out.push(nums(list.chunks([1, 2, 3, 4, 5, 6, 7], 3)));
  const pieces = list.chunks(letters, 2);
  out.push(`${pieces.length} ${pieces[0]?.length ?? -1} ${pieces[2]?.length ?? -1} ${letters.length}`);
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
