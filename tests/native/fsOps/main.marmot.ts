// More of `fs` (Rust `std::fs` names), `paths.*`, `io: Io` and `clock.sleepMs` / `clock.monotonicNs`.

function show<T>(r: Result<T, FsError>, f: (v: T) => string): string {
  return r.kind === "ok" ? f(r.value) : `!${r.error}`;
}

function files(fs: Fs): string[] {
  const out: string[] = [];
  const made = fs.createDirAll("work/deep/er");
  out.push(show(made, () => "made"));
  out.push(show(fs.createDirAll("work/deep/er"), () => "again"));
  out.push(show(fs.writeString("work/a.txt", "hello"), (n) => `wrote ${n}`));
  out.push(show(fs.writeString("work/deep/b.md", "x"), (n) => `wrote ${n}`));
  out.push(show(fs.tryExists("work/a.txt"), (b) => `a ${b}`));
  out.push(show(fs.tryExists("work/none"), (b) => `none ${b}`));
  out.push(show(fs.tryExists("work/deep"), (b) => `deep ${b}`));
  out.push(show(fs.tryExists("../x"), (b) => `up ${b}`));
  const m = fs.metadata("work/a.txt");
  out.push(show(m, (x) => `meta ${x.len} ${x.isDir} ${x.modifiedMs > 1_000_000_000_000}`));
  out.push(show(fs.metadata("work/deep"), (x) => `dir ${x.isDir}`));
  out.push(show(fs.metadata("work/nope"), () => "?"));
  out.push(show(fs.readDir("work"), (es) => es.map((e) => `${e.name}${e.isDir ? "/" : ""}`).join(",")));
  out.push(show(fs.readDir("work/a.txt"), () => "?"));
  out.push(show(fs.readDir("work/nope"), () => "?"));
  out.push(show(fs.listFiles("work"), (xs) => xs.join(",")));
  out.push(show(fs.renameTo("work/a.txt", "work/deep/c.txt"), () => "moved"));
  out.push(show(fs.tryExists("work/a.txt"), (b) => `a ${b}`));
  out.push(show(fs.readToString("work/deep/c.txt"), (t) => t));
  out.push(show(fs.renameTo("work/missing", "work/z"), () => "?"));
  out.push(show(fs.removeFile("work/deep/c.txt"), () => "removed"));
  out.push(show(fs.removeFile("work/deep/c.txt"), () => "?"));
  out.push(show(fs.removeDirAll("work"), () => "gone"));
  out.push(show(fs.tryExists("work"), (b) => `work ${b}`));
  out.push(show(fs.removeDirAll("work"), () => "?"));
  out.push(show(fs.removeFile("/etc/passwd"), () => "?"));
  return out;
}

function bytes(fs: Fs): string[] {
  const out: string[] = [];
  const data = new Uint8Array(5);
  data[0] = 0;
  data[1] = 255;
  data[2] = 10;
  data[3] = 13;
  data[4] = 128;
  out.push(show(fs.writeBytes("bin/data.bin", data), (n) => `wrote ${n}`));
  out.push(show(fs.readBytes("bin/data.bin"), (b) => `read ${b.length}: ${b.join(",")}`));
  out.push(show(fs.metadata("bin/data.bin"), (x) => `len ${x.len}`));
  out.push(show(fs.readBytes("bin/nope"), () => "?"));
  out.push(show(fs.readBytes("bin"), () => "?"));
  return out;
}

function names(): string[] {
  return [
    paths.joinPath("a", "b"),
    paths.joinPath("a/", "b"),
    paths.joinPath("", "b"),
    paths.joinPath("a", "/b"),
    paths.joinPath("a", ""),
    paths.joinPath("out", "logs", "a.txt"),
    paths.joinPath("a", "/b", "c"),
    paths.joinPath("", "", "c"),
    paths.joinPath("only"),
    `${paths.fileName("out/a.txt")}|${paths.fileName("a")}|${paths.fileName("a/b/")}|${paths.fileName("/")}|${paths.fileName("")}|${paths.fileName("a/..")}`,
    `${paths.extension("out/a.txt")}|${paths.extension("a.tar.gz")}|${paths.extension(".bashrc")}|${paths.extension("a.")}|${paths.extension("a")}|${paths.extension("d.x/a")}`,
    `${paths.parent("a/b")}|${paths.parent("a")}|${paths.parent("/a")}|${paths.parent("/")}|${paths.parent("")}|${paths.parent("a/b/")}`,
  ];
}

function timing(clock: Clock): string {
  const t0 = clock.monotonicNs();
  clock.sleepMs(30);
  const dt = clock.monotonicNs() - t0;
  return `slept ${dt >= 25_000_000} ${dt < 5_000_000_000}`;
}

function ending(io: Io): number {
  io.writeStr("streamed ");
  io.writeLine("line");
  return io.writeLine("é");
}

export function main(cli: Cli, fs: Fs, clock: Clock, io: Io, proc: Proc): Exit {
  io.writeLine("start");
  const lines: string[] = [...files(fs), ...bytes(fs), ...names(), timing(clock)];
  const first = io.readLine();
  const second = io.readLine();
  const rest = io.readStdin();
  lines.push(`stdin ${first ?? "-"} | ${second ?? "-"} | ${rest.length}`);
  lines.push(`eof ${io.readLine() ?? "-"} ${io.readStdin().length}`);
  lines.push(`wrote ${ending(io)}`);
  const cat = proc.run("git", ["hash-object", "--stdin"], "hello\n");
  lines.push(cat.kind === "ok" ? `git ${cat.value.code} ${cat.value.stdout.trim()}` : `git ${cat.error}`);
  const none = proc.run("git", ["hash-object", "--stdin"]);
  lines.push(none.kind === "ok" ? `git ${none.value.code} ${none.value.stdout.trim()}` : `git ${none.error}`);
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
