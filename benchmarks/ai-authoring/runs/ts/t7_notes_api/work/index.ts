import type { Database } from "bun:sqlite";
import { Hono } from "hono";
import { z } from "zod";

interface Note {
  id: string;
  title: string;
  body: string;
  version: number;
}

interface NoteSummary {
  id: string;
  title: string;
  version: number;
}

const noteBody = z.object({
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

export function createApp(db: Database): Hono {
  db.run(
    "CREATE TABLE IF NOT EXISTS notes (id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL, version INTEGER NOT NULL)",
  );
  const app = new Hono();

  const findNote = (id: string): Note | null =>
    db
      .query<Note, [string]>("SELECT id, title, body, version FROM notes WHERE id = ?")
      .get(id) ?? null;

  app.post("/v1/notes", async (c) => {
    const body = noteBody.safeParse(await c.req.json().catch(() => null));
    if (!body.success) {
      return c.json(
        errorBody("VALIDATION_ERROR", body.error.issues.map((i) => i.message).join("; ")),
        400,
      );
    }
    const note: Note = {
      id: crypto.randomUUID(),
      title: body.data.title,
      body: body.data.body,
      version: 1,
    };
    db.query("INSERT INTO notes (id, title, body, version) VALUES (?, ?, ?, ?)").run(
      note.id,
      note.title,
      note.body,
      note.version,
    );
    return c.json(note, 201);
  });

  app.get("/v1/notes/:id", (c) => {
    const note = findNote(c.req.param("id"));
    if (note === null) {
      return c.json(errorBody("NOTE_NOT_FOUND", "Note not found"), 404);
    }
    return c.json(note);
  });

  app.patch("/v1/notes/:id", async (c) => {
    const body = patchBody.safeParse(await c.req.json().catch(() => null));
    if (!body.success) {
      return c.json(
        errorBody("VALIDATION_ERROR", body.error.issues.map((i) => i.message).join("; ")),
        400,
      );
    }
    const note = findNote(c.req.param("id"));
    if (note === null) {
      return c.json(errorBody("NOTE_NOT_FOUND", "Note not found"), 404);
    }
    if (body.data.expected_version !== note.version) {
      return c.json(errorBody("VERSION_CONFLICT", "Version does not match"), 409);
    }
    const updated: Note = {
      id: note.id,
      title: body.data.title,
      body: body.data.body,
      version: note.version + 1,
    };
    db.query("UPDATE notes SET title = ?, body = ?, version = ? WHERE id = ?").run(
      updated.title,
      updated.body,
      updated.version,
      updated.id,
    );
    return c.json(updated);
  });

  app.get("/v1/notes", (c) => {
    const q = c.req.query("q");
    const rows = db
      .query<NoteSummary, []>("SELECT id, title, version FROM notes")
      .all()
      .filter((row) => q === undefined || row.title.includes(q));
    rows.sort((a, b) => compareCodePoints(a.title, b.title) || compareCodePoints(a.id, b.id));
    return c.json({ items: rows });
  });

  return app;
}
