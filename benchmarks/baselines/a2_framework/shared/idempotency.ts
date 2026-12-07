import { and, eq } from "drizzle-orm";
import { type A2Database, a2Schema } from "./db.ts";

export interface CachedA2Response {
  readonly status: number;
  readonly body: Record<string, unknown>;
}

const keyLocks = new Map<string, Promise<void>>();

async function withKeyLock<T>(key: string, fn: () => Promise<T>): Promise<T> {
  const prev = keyLocks.get(key) ?? Promise.resolve();
  let release: (() => void) | undefined;
  const next = new Promise<void>((resolve) => {
    release = resolve;
  });
  keyLocks.set(
    key,
    prev.then(() => next),
  );
  await prev;
  try {
    return await fn();
  } finally {
    release?.();
  }
}

export async function withA2Idempotency(
  db: A2Database,
  endpointId: string,
  headerVal: string | undefined,
  ttlSeconds: number,
  fn: () => Promise<CachedA2Response>,
): Promise<CachedA2Response> {
  if (!headerVal) {
    return fn();
  }
  const scopedKey = `${endpointId}:${headerVal}`;
  return withKeyLock(scopedKey, async () => {
    const nowIso = new Date().toISOString();
    const rows = await db.orm
      .select()
      .from(a2Schema.idempotency_keys)
      .where(
        and(
          eq(a2Schema.idempotency_keys.key, scopedKey),
          eq(a2Schema.idempotency_keys.endpoint_id, endpointId),
        ),
      );
    const hit = rows[0];
    if (hit && hit.expires_at > nowIso) {
      return { status: hit.response_status, body: hit.response_body };
    }
    const res = await fn();
    if (res.status >= 200 && res.status < 300) {
      const expiresAt = new Date(Date.now() + ttlSeconds * 1000).toISOString();
      await db.orm
        .insert(a2Schema.idempotency_keys)
        .values({
          key: scopedKey,
          endpoint_id: endpointId,
          response_status: res.status,
          response_body: res.body,
          expires_at: expiresAt,
        })
        .onConflictDoUpdate({
          target: a2Schema.idempotency_keys.key,
          set: {
            response_status: res.status,
            response_body: res.body,
            expires_at: expiresAt,
          },
        });
    }
    return res;
  });
}
