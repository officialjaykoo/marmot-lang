// C functions from the C library every program is linked with.
declare function strlen(ffi: Ffi, s: string): int;
declare function llabs(ffi: Ffi, n: int): int;
declare function cos(ffi: Ffi, x: float): float;
declare function strstr(ffi: Ffi, haystack: string, needle: string): string;
declare function atoll(ffi: Ffi, s: string): int;

function describe(ffi: Ffi, word: string): string {
  return `${word}:${strlen(ffi, word)}`;
}

export function main(cli: Cli, ffi: Ffi): Exit {
  const lines = [
    describe(ffi, "héllo"),
    `${llabs(ffi, -9007199254740993)}`,
    cos(ffi, 0).toFixed(3),
    strstr(ffi, "marmot-lang", "lang"),
    `[${strstr(ffi, "abc", "z")}]`,
    `${atoll(ffi, "123456789012") + 1}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
