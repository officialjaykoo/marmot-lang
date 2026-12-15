export class DomainError extends Error {
  code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
    this.name = "DomainError";
  }
}

export interface TopWordsResult {
  total_words: number;
  unique_words: number;
  top: { word: string; count: number }[];
}

export function top_words(args: { text: string; limit: number }): TopWordsResult {
  const { text, limit } = args;
  if (typeof limit !== "number" || !Number.isInteger(limit) || limit < 1 || limit > 50) {
    throw new DomainError("INVALID_LIMIT", "limit must be an integer between 1 and 50");
  }
  const lowered = (typeof text === "string" ? text : "").toLowerCase();
  const words = lowered.match(/[a-z0-9]+/g) ?? [];
  const counts = new Map<string, number>();
  let total = 0;
  for (const w of words) {
    if (w.length < 2) continue;
    total++;
    counts.set(w, (counts.get(w) ?? 0) + 1);
  }
  const sorted = [...counts.entries()].sort((a, b) => {
    if (a[1] !== b[1]) return b[1] - a[1];
    return a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0;
  });
  return {
    total_words: total,
    unique_words: counts.size,
    top: sorted.slice(0, limit).map(([word, count]) => ({ word, count })),
  };
}
