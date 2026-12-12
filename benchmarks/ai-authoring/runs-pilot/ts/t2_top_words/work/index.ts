export class DomainError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

export async function top_words(args: {
  text: string;
  limit: number;
}): Promise<{
  total_words: number;
  unique_words: number;
  top: { word: string; count: number }[];
}> {
  const { text, limit } = args;
  if (!Number.isInteger(limit) || limit < 1 || limit > 50) {
    throw new DomainError("INVALID_LIMIT", "limit must be between 1 and 50");
  }
  const matches = text.toLowerCase().match(/[a-z0-9]+/g) ?? [];
  const counts = new Map<string, number>();
  let total = 0;
  for (const word of matches) {
    if (word.length < 2) continue;
    total += 1;
    counts.set(word, (counts.get(word) ?? 0) + 1);
  }
  const entries = [...counts.entries()].map(([word, count]) => ({ word, count }));
  entries.sort((a, b) => {
    if (a.count !== b.count) return b.count - a.count;
    if (a.word < b.word) return -1;
    if (a.word > b.word) return 1;
    return 0;
  });
  return {
    total_words: total,
    unique_words: entries.length,
    top: entries.slice(0, limit),
  };
}
