// marmot: TS syntax, no async/Promise/npm
type Entry = { word: string; count: int };
type Summary = { total_words: int; unique_words: int; top: Entry[] };

export function top_words(text: string, limit: int): Result<Summary, "INVALID_LIMIT"> {
  if (limit < 1 || limit > 50) return err("INVALID_LIMIT");
  const words = text.toLowerCase().split(/[^a-z0-9]+/).filter((w) => w.length >= 2);
  const counts = new Map<string, int>();
  for (const w of words) {
    counts.set(w, (counts.get(w) ?? 0) + 1);
  }
  const entries = map.keys(counts).map((word) => ({ word, count: counts.get(word) ?? 0 }));
  const sorted = entries.toSorted((a, b) =>
    a.count !== b.count ? b.count - a.count : a.word < b.word ? -1 : a.word > b.word ? 1 : 0,
  );
  return ok({ total_words: words.length, unique_words: entries.length, top: sorted.slice(0, limit) });
}
