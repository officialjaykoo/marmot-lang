// marmot: TS syntax, no async/Promise/npm
function fail(code: int, error: string, message: string): Exit {
  return { code, stdout: "", stderr: `${JSON.stringify({ error: { code: error, message } })}\n` };
}

export function main(cli: Cli, fs: Fs): Exit {
  const dir = cli.args[0];
  if (dir === undefined) return fail(2, "INVALID_ARGUMENTS", "dir is required");
  const listed = fs.listFiles(dir);
  if (listed.kind === "err") {
    if (listed.error === "OUTSIDE_ROOT") return fail(1, "PATH_OUTSIDE_WORKSPACE", dir);
    return fail(1, "DIR_NOT_FOUND", dir);
  }
  const files = listed.value.filter((p) => p.endsWith(".md") && p !== "INDEX.md");
  let text = "# Index\n\n";
  for (const p of files) {
    const read = fs.readToString(`${dir}/${p}`);
    const content = read.kind === "ok" ? read.value : "";
    const heading = content.split("\n").find((l) => l.startsWith("# "));
    const name = p.split("/").at(-1) ?? p;
    const title = heading !== undefined ? heading.slice(2).trim() : name.slice(0, -3);
    text += `- [${title}](${p})\n`;
  }
  const written = fs.writeString(`${dir}/INDEX.md`, text);
  if (written.kind === "err") return fail(1, "PATH_OUTSIDE_WORKSPACE", dir);
  return {
    code: 0,
    stdout: `${JSON.stringify({ count: files.length, output_path: `${dir}/INDEX.md` })}\n`,
    stderr: "",
  };
}
