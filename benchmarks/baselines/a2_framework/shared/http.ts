import type { z } from "zod";
import { A2UpstreamError } from "./errors.ts";

export async function runWithConcurrencyLimit<T>(
  maxConcurrency: number,
  tasks: readonly (() => Promise<T>)[],
): Promise<PromiseSettledResult<T>[]> {
  const limit = Math.max(1, maxConcurrency);
  let active = 0;
  const queue: (() => void)[] = [];

  async function acquire(): Promise<void> {
    if (active < limit) {
      active += 1;
      return;
    }
    await new Promise<void>((resolve) => {
      queue.push(resolve);
    });
    active += 1;
  }

  function release(): void {
    active -= 1;
    const next = queue.shift();
    if (next) {
      next();
    }
  }

  const wrapped = tasks.map(async (task) => {
    await acquire();
    try {
      return await task();
    } finally {
      release();
    }
  });

  return Promise.allSettled(wrapped);
}

export type A2FetchLike = (input: string | URL | Request, init?: RequestInit) => Promise<Response>;

export async function fetchWithRetryAndTimeout<TResponse, TFallback = TResponse>(opts: {
  fetchImpl: A2FetchLike;
  url: string;
  timeoutMs: number;
  maxAttempts?: number;
  baseMs?: number;
  schema: z.ZodType<TResponse>;
  fallback?: TFallback;
}): Promise<{ data: TResponse | TFallback; usedFallback: boolean }> {
  const maxAttempts = opts.maxAttempts ?? 1;
  const baseMs = opts.baseMs ?? 50;
  let lastErr: unknown;

  for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
    try {
      const res = await opts.fetchImpl(opts.url, {
        method: "GET",
        signal: AbortSignal.timeout(opts.timeoutMs),
      });
      if (!res.ok) {
        if (res.status >= 400 && res.status < 500) {
          throw new A2UpstreamError(`Upstream ${opts.url} returned ${res.status}`);
        }
        throw new Error(`Upstream ${opts.url} returned ${res.status}`);
      }
      const raw: unknown = await res.json();
      const parsed = opts.schema.safeParse(raw);
      if (!parsed.success) {
        throw new A2UpstreamError(`Invalid upstream response from ${opts.url}`);
      }
      return { data: parsed.data, usedFallback: false };
    } catch (err) {
      lastErr = err;
      const is4xx = err instanceof A2UpstreamError && /returned 4\d\d$/.test(err.message);
      if (is4xx || attempt >= maxAttempts) {
        break;
      }
      await new Promise((resolve) => setTimeout(resolve, baseMs * 2 ** (attempt - 1)));
    }
  }

  if (opts.fallback !== undefined) {
    return { data: opts.fallback, usedFallback: true };
  }
  if (lastErr instanceof A2UpstreamError) {
    throw lastErr;
  }
  const msg = lastErr instanceof Error ? lastErr.message : String(lastErr);
  throw new A2UpstreamError(msg);
}
