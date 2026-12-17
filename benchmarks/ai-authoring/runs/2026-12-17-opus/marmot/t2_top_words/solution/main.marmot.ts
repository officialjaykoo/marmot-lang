// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts.

export type WordCount = { word: string; count: int };
export type TopWords = { total_words: int; unique_words: int; top: WordCount[] };

function isWordChar(c: int): boolean {
  return (c >= 97 && c <= 122) || (c >= 48 && c <= 57);
}

export function top_words(text: string, limit: int): Result<TopWords, "INVALID_LIMIT"> {
  if (limit < 1 || limit > 50) {
    return err("INVALID_LIMIT");
  }
  const lower = text.toLowerCase();
  const counts = new Map<string, int>();
  let total: int = 0;
  let start: int = -1;
  for (let i: int = 0; i <= lower.length; i++) {
    const inWord = i < lower.length && isWordChar(lower.codePointAt(i) ?? -1);
    if (inWord) {
      if (start < 0) {
        start = i;
      }
    } else if (start >= 0) {
      if (i - start >= 2) {
        const w = lower.slice(start, i);
        counts.set(w, (counts.get(w) ?? 0) + 1);
        total = total + 1;
      }
      start = -1;
    }
  }
  const entries: WordCount[] = [];
  for (const [word, count] of counts) {
    entries.push({ word, count });
  }
  entries.sort((a, b) => {
    if (a.count !== b.count) {
      return b.count - a.count;
    }
    return a.word < b.word ? -1 : a.word > b.word ? 1 : 0;
  });
  return ok({ total_words: total, unique_words: entries.length, top: entries.slice(0, limit) });
}
