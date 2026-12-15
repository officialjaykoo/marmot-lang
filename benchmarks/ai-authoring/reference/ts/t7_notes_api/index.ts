import type { DatabaseSync } from "node:sqlite";
import { Hono } from "hono";
import { z } from "zod";

interface Note {
  id: string;
  title: string;
  body: string;
  version: number;
}

const createBody = z.object({
  title: z.string().min(1).max(80),
  body: z.string().max(2000),
});

const patchBody = z.object({
  title: z.string().min(1).max(80),
  body: z.string().max(2000),
  expected_version: z.number().int(),
});

function errorBody(code: string, message: string): { error: { code: string; message: string } } {
  return { error: { code, message } };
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

export function createApp(db: DatabaseSync): Hono {
  db.exec(
    "CREATE TABLE IF NOT EXISTS notes (id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL, version INTEGER NOT NULL)",
  );
  const app = new Hono();

  const toNote = (row: Record<string, unknown>): Note => ({
    id: String(row.id),
    title: String(row.title),
    body: String(row.body),
    version: Number(row.version),
  });
  const find = (id: string): Note | null => {
    const row = db.prepare("SELECT id, title, body, version FROM notes WHERE id = ?").get(id);
    return row === undefined ? null : toNote(row);
  };

  app.post("/v1/notes", async (c) => {
    const parsed = createBody.safeParse(await c.req.json().catch(() => null));
    if (!parsed.success) {
      return c.json(
        errorBody("VALIDATION_ERROR", parsed.error.issues.map((i) => i.message).join("; ")),
        400,
      );
    }
    const note: Note = { id: crypto.randomUUID(), ...parsed.data, version: 1 };
    db.prepare("INSERT INTO notes (id, title, body, version) VALUES (?, ?, ?, ?)").run(
      note.id,
      note.title,
      note.body,
      note.version,
    );
    return c.json(note, 201);
  });

  app.get("/v1/notes/:id", (c) => {
    const note = find(c.req.param("id"));
    if (note === null) {
      return c.json(errorBody("NOTE_NOT_FOUND", "Note not found"), 404);
    }
    return c.json(note);
  });

  app.patch("/v1/notes/:id", async (c) => {
    const parsed = patchBody.safeParse(await c.req.json().catch(() => null));
    if (!parsed.success) {
      return c.json(
        errorBody("VALIDATION_ERROR", parsed.error.issues.map((i) => i.message).join("; ")),
        400,
      );
    }
    const id = c.req.param("id");
    const current = find(id);
    if (current === null) {
      return c.json(errorBody("NOTE_NOT_FOUND", "Note not found"), 404);
    }
    if (current.version !== parsed.data.expected_version) {
      return c.json(errorBody("VERSION_CONFLICT", "The note was changed by someone else"), 409);
    }
    const updated: Note = {
      id,
      title: parsed.data.title,
      body: parsed.data.body,
      version: current.version + 1,
    };
    db.prepare("UPDATE notes SET title = ?, body = ?, version = ? WHERE id = ?").run(
      updated.title,
      updated.body,
      updated.version,
      id,
    );
    return c.json(updated);
  });

  app.get("/v1/notes", (c) => {
    const q = c.req.query("q") ?? "";
    const rows = db.prepare("SELECT id, title, body, version FROM notes").all().map(toNote);
    const items = rows
      .filter((n) => n.title.includes(q))
      .sort((a, b) => compareCodePoints(a.title, b.title) || compareCodePoints(a.id, b.id))
      .map((n) => ({ id: n.id, title: n.title, version: n.version }));
    return c.json({ items });
  });

  return app;
}
