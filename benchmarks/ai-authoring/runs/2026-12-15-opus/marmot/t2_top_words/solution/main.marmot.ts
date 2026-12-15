// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts. Receipt of the last verified build: VERIFIED.md.

type WordCount = { word: string; count: int };
type TopWords = { total_words: int; unique_words: int; top: WordCount[] };

function isWordChar(c: string): boolean {
  return (c >= "a" && c <= "z") || (c >= "0" && c <= "9");
}

function splitWords(text: string): string[] {
  const words: string[] = [];
  let cur = "";
  for (const c of str.chars(text.toLowerCase())) {
    if (c.length === 1 && isWordChar(c)) {
      cur = cur + c;
    } else {
      if (cur.length >= 2) {
        words.push(cur);
      }
      cur = "";
    }
  }
  if (cur.length >= 2) {
    words.push(cur);
  }
  return words;
}

export function top_words(text: string, limit: int): Result<TopWords, "INVALID_LIMIT"> {
  if (limit < 1 || limit > 50) {
    return err("INVALID_LIMIT");
  }
  const words = splitWords(text);
  const counts = new Map<string, int>();
  for (const w of words) {
    counts.set(w, (counts.get(w) ?? 0) + 1);
  }
  const entries: WordCount[] = [];
  for (const [w, n] of counts) {
    entries.push({ word: w, count: n });
  }
  const sorted = entries.toSorted((a: WordCount, b: WordCount): number => {
    if (a.count !== b.count) {
      return b.count - a.count;
    }
    if (a.word < b.word) {
      return -1;
    }
    if (a.word > b.word) {
      return 1;
    }
    return 0;
  });
  return ok({ total_words: words.length, unique_words: entries.length, top: sorted.slice(0, limit) });
}
