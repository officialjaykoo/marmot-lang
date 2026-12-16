// t2 top_words: word frequencies, sorted by count desc then word (code point order).
type Entry = { word: string; count: int };
type Summary = { total_words: int; unique_words: int; top: Entry[] };

export function top_words(text: string, limit: int): Result<Summary, "INVALID_LIMIT"> {
  if (limit < 1 || limit > 50) {
    return err("INVALID_LIMIT");
  }
  const words = text
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter((w) => str.charCount(w) >= 2);
  let counts: Map<string, int> = map.empty();
  for (const w of words) {
    counts = map.set(counts, w, unwrapOr(counts.get(w), 0) + 1);
  }
  const entries: Entry[] = map
    .keys(counts)
    .map((word) => ({ word, count: unwrapOr(counts.get(word), 0) }));
  const sorted = entries.toSorted((a, b) =>
    a.count !== b.count ? b.count - a.count : str.cmp(a.word, b.word),
  );
  return ok({
    total_words: words.length,
    unique_words: sorted.length,
    top: sorted.slice(0, limit),
  });
}
