export class DomainError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
    this.code = code;
  }
}

function compareCodePoints(a: string, b: string): number {
  const left = Array.from(a, (ch) => ch.codePointAt(0) ?? 0);
  const right = Array.from(b, (ch) => ch.codePointAt(0) ?? 0);
  for (let i = 0; i < Math.min(left.length, right.length); i += 1) {
    const diff = (left[i] ?? 0) - (right[i] ?? 0);
    if (diff !== 0) {
      return diff;
    }
  }
  return left.length - right.length;
}

export async function top_words(args: { text: string; limit: number }): Promise<{
  total_words: number;
  unique_words: number;
  top: { word: string; count: number }[];
}> {
  if (args.limit < 1 || args.limit > 50) {
    throw new DomainError("INVALID_LIMIT", "limit must be between 1 and 50");
  }
  const words = (args.text.toLowerCase().match(/[a-z0-9]+/g) ?? []).filter((w) => w.length >= 2);
  const counts = new Map<string, number>();
  for (const w of words) {
    counts.set(w, (counts.get(w) ?? 0) + 1);
  }
  const entries = [...counts.entries()].map(([word, count]) => ({ word, count }));
  entries.sort((a, b) => b.count - a.count || compareCodePoints(a.word, b.word));
  return {
    total_words: words.length,
    unique_words: entries.length,
    top: entries.slice(0, args.limit),
  };
}
