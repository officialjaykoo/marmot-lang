export class DomainError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
    this.code = code;
  }
}

export async function top_words(args: { text: string; limit: number }): Promise<{
  total_words: number;
  unique_words: number;
  top: { word: string; count: number }[];
}> {
  const { text, limit } = args;
  if (!Number.isInteger(limit) || limit < 1 || limit > 50) {
    throw new DomainError("INVALID_LIMIT", "limit must be between 1 and 50");
  }
  const words = (text.toLowerCase().match(/[a-z0-9]+/g) ?? []).filter((w) => w.length >= 2);
  const counts = new Map<string, number>();
  for (const word of words) {
    counts.set(word, (counts.get(word) ?? 0) + 1);
  }
  const sorted = [...counts.entries()]
    .map(([word, count]) => ({ word, count }))
    .sort((a, b) => {
      if (a.count !== b.count) {
        return b.count - a.count;
      }
      return a.word < b.word ? -1 : a.word > b.word ? 1 : 0;
    });
  return {
    total_words: words.length,
    unique_words: counts.size,
    top: sorted.slice(0, limit),
  };
}
