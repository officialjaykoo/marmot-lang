import { io, so } from "./h.marmot.ts";

// Cases follow test262 built-ins/String/prototype/* (positions are UTF-16 code units).
export function main(cli: Cli): Exit {
  const s = "héllo 😀 wörld";
  const e = "";
  const lines: string[] = [
    `length ${s.length} ${e.length} ${"😀".length}`,
    `slice ${s.slice(1, 4)}|${s.slice(-5)}|${s.slice(4, 1)}|${s.slice(-100, 2)}|${s.slice(3, 100)}|${s.slice(0)}`,
    `substring ${s.substring(4, 1)}|${s.substring(-3, 2)}|${s.substring(9)}|${s.substring(2, 2)}`,
    `at ${so(s.at(0))}|${so(s.at(-1))}|${so(s.at(100))}|${so(s.at(-100))}|${so(e.at(0))}`,
    `charAt ${s.charAt(1)}|${s.charAt(-1)}|${s.charAt(99)}|`,
    `codePointAt ${io(s.codePointAt(6))} ${io(s.codePointAt(0))} ${io(s.codePointAt(99))} ${io(s.codePointAt(-1))}`,
    `indexOf ${s.indexOf("l")} ${s.indexOf("zz")} ${s.indexOf("")} ${s.indexOf("w")} ${e.indexOf("")}`,
    `lastIndexOf ${s.lastIndexOf("l")} ${s.lastIndexOf("zz")} ${s.lastIndexOf("")} ${"aaa".lastIndexOf("aa")}`,
    `includes ${s.includes("😀")} ${s.includes("")} ${s.includes("x")} ${s.startsWith("hé")} ${s.endsWith("rld")}`,
    `padStart ${"5".padStart(3, "0")}|${"abc".padStart(6, "12")}|${"abc".padStart(2)}|${"abc".padStart(5)}|${"abc".padStart(5, "")}`,
    `padEnd ${"5".padEnd(3, "0")}|${"abc".padEnd(8, "xy")}|${"abc".padEnd(1)}|${"abc".padEnd(4)}|`,
    `repeat ${"ab".repeat(3)}|${"ab".repeat(0)}|${e.repeat(5)}|`,
    `trim [${"  a b \t\n".trim()}] [${"  a ".trimStart()}] [${"  a ".trimEnd()}] [${" x　".trim()}] [${"\u0085x\ufeff".trim()}]`,
    `case ${"Straße".toUpperCase()} ${"ÀB".toLowerCase()} ${s.toUpperCase()}`,
    `replace ${"a-b-c".replace("-", "+")} ${"a-b-c".replaceAll("-", "+")} ${"abc".replace("", "_")} ${"abc".replace("b", "[$&]")} ${"abc".replace("b", "$$")} ${"abc".replace("b", "$`|$'")} ${"abc".replace("x", "y")}`,
    `split ${"a,b,,c".split(",").join("|")} ${"abc".split("").join("|")} ${e.split(",").length} ${"a1b22c".split(/[0-9]+/).join("|")}`,
    `concat ${"a".concat()} ${"a".concat("b", "c")} ${s.toString() === s}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
