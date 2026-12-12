import type { Database } from "bun:sqlite";
import { z } from "zod";

type NoteRow = { id: string; title: string; body: string; version: number };

const cpLen = (s: string): number => [...s].length;

const titleSchema = z.string().refine((s) => cpLen(s) >= 1 && cpLen(s) <= 80);
const bodySchema = z.string().refine((s) => cpLen(s) <= 2000);

const createSchema = z.object({ title: titleSchema, body: bodySchema });
const patchSchema = z.object({
  title: titleSchema,
  body: bodySchema,
  expected_version: z.number().int(),
});

function json(status: number, data: unknown): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function err(status: number, code: string, message: string): Response {
  return json(status, { error: { code, message } });
}

function compareCodePoints(a: string, b: string): number {
  const x = [...a];
  const y = [...b];
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) {
    const cx = x[i]?.codePointAt(0) ?? 0;
    const cy = y[i]?.codePointAt(0) ?? 0;
    if (cx !== cy) return cx < cy ? -1 : 1;
  }
  return x.length === y.length ? 0 : x.length < y.length ? -1 : 1;
}

async function readBody(req: Request): Promise<unknown> {
  try {
    return await req.json();
  } catch {
    return undefined;
  }
}

export function createApp(db: Database): {
  fetch(req: Request): Response | Promise<Response>;
} {
  db.run(
    "CREATE TABLE IF NOT EXISTS notes (id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL, version INTEGER NOT NULL)",
  );

  const getNote = (id: string): NoteRow | null =>
    db
      .query<NoteRow, [string]>(
        "SELECT id, title, body, version FROM notes WHERE id = ?",
      )
      .get(id);

  const notFound = (): Response =>
    err(404, "NOTE_NOT_FOUND", "note not found");
  const invalid = (): Response =>
    err(400, "VALIDATION_ERROR", "invalid request body");

  return {
    async fetch(req: Request): Promise<Response> {
      const url = new URL(req.url);
      const path = url.pathname;
      const method = req.method;

      if (path === "/v1/notes") {
        if (method === "POST") {
          const parsed = createSchema.safeParse(await readBody(req));
          if (!parsed.success) return invalid();
          const id = crypto.randomUUID();
          const { title, body } = parsed.data;
          db.query<unknown, [string, string, string, number]>(
            "INSERT INTO notes (id, title, body, version) VALUES (?, ?, ?, ?)",
          ).run(id, title, body, 1);
          return json(201, { id, title, body, version: 1 });
        }
        if (method === "GET") {
          const q = url.searchParams.get("q");
          const rows = db
            .query<NoteRow, []>("SELECT id, title, body, version FROM notes")
            .all();
          const items = rows
            .filter((r) => q === null || r.title.includes(q))
            .sort(
              (a, b) =>
                compareCodePoints(a.title, b.title) ||
                compareCodePoints(a.id, b.id),
            )
            .map((r) => ({ id: r.id, title: r.title, version: r.version }));
          return json(200, { items });
        }
        return err(405, "METHOD_NOT_ALLOWED", "method not allowed");
      }

      const m = /^\/v1\/notes\/([^/]+)$/.exec(path);
      if (m) {
        const id = decodeURIComponent(m[1] ?? "");
        if (method === "GET") {
          const note = getNote(id);
          return note ? json(200, note) : notFound();
        }
        if (method === "PATCH") {
          const parsed = patchSchema.safeParse(await readBody(req));
          if (!parsed.success) return invalid();
          const note = getNote(id);
          if (!note) return notFound();
          const { title, body, expected_version } = parsed.data;
          if (expected_version !== note.version) {
            return err(409, "VERSION_CONFLICT", "version conflict");
          }
          const version = note.version + 1;
          db.query<unknown, [string, string, number, string]>(
            "UPDATE notes SET title = ?, body = ?, version = ? WHERE id = ?",
          ).run(title, body, version, id);
          return json(200, { id, title, body, version });
        }
        return err(405, "METHOD_NOT_ALLOWED", "method not allowed");
      }

      return err(404, "NOT_FOUND", "route not found");
    },
  };
}
