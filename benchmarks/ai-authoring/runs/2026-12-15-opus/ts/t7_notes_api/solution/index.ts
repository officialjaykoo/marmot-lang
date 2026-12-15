import type { DatabaseSync } from 'node:sqlite';
import { randomUUID } from 'node:crypto';

interface Note {
  id: string;
  title: string;
  body: string;
  version: number;
}

function json(status: number, data: unknown): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function error(status: number, code: string, message: string): Response {
  return json(status, { error: { code, message } });
}

function cpLen(s: string): number {
  let n = 0;
  for (const _ of s) n++;
  return n;
}

function compareCodePoints(a: string, b: string): number {
  const ai = a[Symbol.iterator]();
  const bi = b[Symbol.iterator]();
  for (;;) {
    const x = ai.next();
    const y = bi.next();
    if (x.done === true) return y.done === true ? 0 : -1;
    if (y.done === true) return 1;
    const cx = x.value.codePointAt(0) ?? 0;
    const cy = y.value.codePointAt(0) ?? 0;
    if (cx !== cy) return cx < cy ? -1 : 1;
  }
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

type Validated<T> = { ok: true; value: T } | { ok: false; message: string };

function validateContent(v: Record<string, unknown>): Validated<{ title: string; body: string }> {
  const { title, body } = v;
  if (typeof title !== 'string') return { ok: false, message: 'title must be a string' };
  const tl = cpLen(title);
  if (tl < 1 || tl > 80) return { ok: false, message: 'title must be 1 to 80 characters' };
  if (typeof body !== 'string') return { ok: false, message: 'body must be a string' };
  if (cpLen(body) > 2000) return { ok: false, message: 'body must be at most 2000 characters' };
  return { ok: true, value: { title, body } };
}

async function readJson(req: Request): Promise<unknown> {
  try {
    return await req.json();
  } catch {
    return undefined;
  }
}

function toNote(row: Record<string, unknown> | undefined): Note | undefined {
  if (row === undefined) return undefined;
  return {
    id: String(row['id']),
    title: String(row['title']),
    body: String(row['body']),
    version: Number(row['version']),
  };
}

export function createApp(db: DatabaseSync): { fetch(req: Request): Promise<Response> } {
  db.exec(`CREATE TABLE IF NOT EXISTS notes (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    version INTEGER NOT NULL
  )`);

  const getNote = (id: string): Note | undefined =>
    toNote(db.prepare('SELECT id, title, body, version FROM notes WHERE id = ?').get(id));

  async function handle(req: Request): Promise<Response> {
    const url = new URL(req.url);
    const path = url.pathname.replace(/\/+$/, '');
    const method = req.method.toUpperCase();

    if (path === '/v1/notes') {
      if (method === 'POST') {
        const data = await readJson(req);
        if (!isRecord(data)) return error(400, 'VALIDATION_ERROR', 'body must be a JSON object');
        const v = validateContent(data);
        if (!v.ok) return error(400, 'VALIDATION_ERROR', v.message);
        const note: Note = { id: randomUUID(), title: v.value.title, body: v.value.body, version: 1 };
        db.prepare('INSERT INTO notes (id, title, body, version) VALUES (?, ?, ?, ?)').run(
          note.id,
          note.title,
          note.body,
          note.version,
        );
        return json(201, note);
      }
      if (method === 'GET') {
        const q = url.searchParams.get('q');
        const rows = db.prepare('SELECT id, title, version FROM notes').all();
        const items = rows
          .map((r) => ({ id: String(r['id']), title: String(r['title']), version: Number(r['version']) }))
          .filter((n) => q === null || n.title.includes(q))
          .sort((a, b) => compareCodePoints(a.title, b.title) || compareCodePoints(a.id, b.id));
        return json(200, { items });
      }
      return error(405, 'METHOD_NOT_ALLOWED', 'method not allowed');
    }

    const m = /^\/v1\/notes\/([^/]+)$/.exec(path);
    if (m !== null && m[1] !== undefined) {
      const id = decodeURIComponent(m[1]);
      if (method === 'GET') {
        const note = getNote(id);
        if (note === undefined) return error(404, 'NOTE_NOT_FOUND', 'note not found');
        return json(200, note);
      }
      if (method === 'PATCH') {
        const data = await readJson(req);
        if (!isRecord(data)) return error(400, 'VALIDATION_ERROR', 'body must be a JSON object');
        const v = validateContent(data);
        if (!v.ok) return error(400, 'VALIDATION_ERROR', v.message);
        const ev = data['expected_version'];
        if (typeof ev !== 'number' || !Number.isInteger(ev)) {
          return error(400, 'VALIDATION_ERROR', 'expected_version must be an integer');
        }
        const note = getNote(id);
        if (note === undefined) return error(404, 'NOTE_NOT_FOUND', 'note not found');
        if (note.version !== ev) {
          return error(409, 'VERSION_CONFLICT', `expected version ${ev} but current version is ${note.version}`);
        }
        const result = db
          .prepare('UPDATE notes SET title = ?, body = ?, version = version + 1 WHERE id = ? AND version = ?')
          .run(v.value.title, v.value.body, id, ev);
        if (Number(result.changes) !== 1) {
          return error(409, 'VERSION_CONFLICT', 'note was modified concurrently');
        }
        const updated: Note = { id, title: v.value.title, body: v.value.body, version: ev + 1 };
        return json(200, updated);
      }
      return error(405, 'METHOD_NOT_ALLOWED', 'method not allowed');
    }

    return error(404, 'NOT_FOUND', 'route not found');
  }

  return {
    async fetch(req: Request): Promise<Response> {
      try {
        return await handle(req);
      } catch (e) {
        return error(500, 'INTERNAL_ERROR', e instanceof Error ? e.message : 'internal error');
      }
    },
  };
}
