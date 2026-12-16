// Stream 1,000,000 lines to standard output with io.writeLine (buffered 64 KiB, no output string kept).
export function main(cli: Cli, io: Io): Exit {
  for (let i = 0; i < 1000000; i++) {
    io.writeLine(`line ${i} ${(i * 7) % 13}`);
  }
  return { code: 0, stdout: "", stderr: "" };
}
