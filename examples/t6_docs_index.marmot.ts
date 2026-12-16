// t6 docs_index (CLI): write INDEX.md listing the Markdown files under a folder.
function fail(exitCode: int, code: string, message: string): Exit {
  return {
    code: exitCode,
    stdout: "",
    stderr: `${json.toString(json.encode({ error: { code, message } }))}\n`,
  };
}

function fsFail(e: FsError): Exit {
  switch (e) {
    case "OUTSIDE_ROOT":
      return fail(1, "PATH_OUTSIDE_WORKSPACE", "path is outside the workspace");
    case "NOT_FOUND":
    case "NOT_A_DIR":
      return fail(1, "DIR_NOT_FOUND", "folder not found");
    case "IO_ERROR":
      return fail(1, "IO_ERROR", "file could not be read or written");
  }
}

function titleOf(path: string, content: string): string {
  for (const line of content.split("\n")) {
    const rest = str.stripPrefix(line, "# ");
    if (rest.kind === "some") {
      return rest.value.trim();
    }
  }
  const parts = path.split("/");
  const name = unwrapOr(parts[parts.length - 1], path);
  return unwrapOr(str.stripSuffix(name, ".md"), name);
}

export function main(cli: Cli, fs: Fs): Exit {
  const dir = cli.args[0];
  if (dir.kind === "none") {
    return fail(2, "INVALID_ARGUMENTS", "missing argument dir");
  }
  const listed = fs.listFiles(dir.value);
  if (listed.kind === "err") {
    return fsFail(listed.error);
  }
  const files = listed.value.filter((p) => p.endsWith(".md") && p !== "INDEX.md");
  let text = "# Index\n\n";
  for (const path of files) {
    const content = fs.readToString(`${dir.value}/${path}`);
    if (content.kind === "err") {
      return fsFail(content.error);
    }
    text = `${text}- [${titleOf(path, content.value)}](${path})\n`;
  }
  const output = `${dir.value}/INDEX.md`;
  const written = fs.writeString(output, text);
  if (written.kind === "err") {
    return fsFail(written.error);
  }
  return {
    code: 0,
    stdout: `${json.toString(json.encode({ count: files.length, output_path: output }))}\n`,
    stderr: "",
  };
}
