// s.charCodeAt(i) where 0 <= i < s.length is known: the UTF-16 code unit, as in TS
function isWordChar(c: int): boolean {
  return (c >= 97 && c <= 122) || (c >= 48 && c <= 57);
}

function wordChars(s: string): int {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    if (isWordChar(s.charCodeAt(i))) {
      n += 1;
    }
  }
  return n;
}

// the last position is one past the end: `i < s.length &&` guards the read
function wordRuns(s: string): int {
  let runs = 0;
  let inWord = false;
  for (let i = 0; i < s.length + 1; i++) {
    const here = i < s.length && isWordChar(s.charCodeAt(i));
    if (here && !inWord) {
      runs += 1;
    }
    inWord = here;
  }
  return runs;
}

function sumUnits(s: string): int {
  let sum = 0;
  for (let i = 0; i < s.length; i++) {
    sum += s.charCodeAt(i);
  }
  return sum;
}

export function main(cli: Cli): Exit {
  const words = ["abc", "héllo", "a\u{1F600}b", "", "x1 y2", "\u{10000}\u{10FFFF}"];
  let out = "";
  for (const w of words) {
    out += `${w.length} ${wordChars(w)} ${wordRuns(w)} ${sumUnits(w)}\n`;
  }
  return { code: 0, stdout: out, stderr: "" };
}
