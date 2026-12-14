// Where JS throws RangeError, the program stops (exit 101) with a message.
export function main(cli: Cli): Exit {
  const which = unwrapOr(list.get(cli.args, 0), "");
  const xs = [1, 2, 3];
  let out = "fine";
  if (which === "repeat") {
    out = "ab".repeat(-1);
  } else if (which === "with") {
    out = `${xs.with(3, 0).length}`;
  } else if (which === "toFixed") {
    out = (1.5).toFixed(101);
  } else if (which === "withNegative") {
    out = `${xs.with(-4, 0).length}`;
  }
  return { code: 0, stdout: `${out}\n`, stderr: "" };
}
