import { assertEqual, assertTrue } from "../../harness/assert.ts";
import type { TaskCases, TaskInstance } from "../../harness/types.ts";

interface NoteBody {
  id?: unknown;
  title?: unknown;
  body?: unknown;
  version?: unknown;
}

const MISSING_ID = "22222222-2222-4222-8222-222222222222";

function send(method: string, body: unknown): RequestInit {
  return {
    method,
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  };
}

async function createNote(t: TaskInstance, title: string, body = ""): Promise<string> {
  const res = await t.request("/v1/notes", send("POST", { title, body }));
  assertEqual(res.status, 201, `create ${title}: status`);
  const note = (await res.json()) as NoteBody;
  assertTrue(typeof note.id === "string", "created note has an id");
  return String(note.id);
}

async function errorCode(res: Response): Promise<unknown> {
  const body = (await res.json()) as { error?: { code?: unknown } };
  return body.error?.code;
}

async function listTitles(t: TaskInstance, query = ""): Promise<unknown[]> {
  const res = await t.request(`/v1/notes${query}`);
  assertEqual(res.status, 200, "list status");
  const body = (await res.json()) as { items?: { title: unknown }[] };
  return (body.items ?? []).map((i) => i.title);
}

const tasks: TaskCases = {
  taskId: "t7_notes_api",
  cases: [
    {
      name: "POST /v1/notes creates a note with version 1 and a generated id",
      async run(t) {
        const res = await t.request("/v1/notes", send("POST", { title: "Todo", body: "milk" }));
        assertEqual(res.status, 201, "status");
        const note = (await res.json()) as NoteBody;
        assertTrue(typeof note.id === "string" && note.id.length >= 8, "id is a string");
        assertEqual(
          [note.title, note.body, note.version],
          ["Todo", "milk", 1],
          "title, body and version",
        );
      },
    },
    {
      name: "GET /v1/notes/:id returns the created note",
      async run(t) {
        const id = await createNote(t, "Plan", "step one");
        const res = await t.request(`/v1/notes/${id}`);
        assertEqual(res.status, 200, "status");
        assertEqual(await res.json(), { id, title: "Plan", body: "step one", version: 1 }, "body");
      },
    },
    {
      name: "an empty body text is allowed",
      async run(t) {
        const res = await t.request("/v1/notes", send("POST", { title: "Blank", body: "" }));
        assertEqual(res.status, 201, "status");
        const note = (await res.json()) as NoteBody;
        assertEqual(note.body, "", "body");
      },
    },
    {
      name: "GET /v1/notes/:id for an unknown id returns 404 NOTE_NOT_FOUND",
      async run(t) {
        const res = await t.request(`/v1/notes/${MISSING_ID}`);
        assertEqual(res.status, 404, "status");
        assertEqual(await errorCode(res), "NOTE_NOT_FOUND", "error code");
      },
    },
    {
      name: "POST /v1/notes with an invalid body returns 400 VALIDATION_ERROR",
      async run(t) {
        const bad: unknown[] = [
          { title: "", body: "x" },
          { title: "t".repeat(81), body: "x" },
          { title: "ok", body: "b".repeat(2001) },
          { title: "ok" },
          { body: "x" },
          { title: 5, body: "x" },
        ];
        for (const payload of bad) {
          const res = await t.request("/v1/notes", send("POST", payload));
          assertEqual(res.status, 400, `status for ${JSON.stringify(payload).slice(0, 40)}`);
          assertEqual(await errorCode(res), "VALIDATION_ERROR", "error code");
        }
      },
    },
    {
      name: "titles and bodies at the length limits are accepted",
      async run(t) {
        const res = await t.request(
          "/v1/notes",
          send("POST", { title: "t".repeat(80), body: "b".repeat(2000) }),
        );
        assertEqual(res.status, 201, "status");
      },
    },
    {
      name: "PATCH with the current version updates title and body and bumps the version",
      async run(t) {
        const id = await createNote(t, "Old", "old body");
        const res = await t.request(
          `/v1/notes/${id}`,
          send("PATCH", { title: "New", body: "new body", expected_version: 1 }),
        );
        assertEqual(res.status, 200, "status");
        assertEqual(
          await res.json(),
          { id, title: "New", body: "new body", version: 2 },
          "patched",
        );
        const again = await t.request(
          `/v1/notes/${id}`,
          send("PATCH", { title: "Newer", body: "", expected_version: 2 }),
        );
        assertEqual(again.status, 200, "second patch status");
        assertEqual(
          await again.json(),
          { id, title: "Newer", body: "", version: 3 },
          "second patch",
        );
        const got = await t.request(`/v1/notes/${id}`);
        assertEqual(await got.json(), { id, title: "Newer", body: "", version: 3 }, "stored note");
      },
    },
    {
      name: "PATCH with a stale version returns 409 VERSION_CONFLICT and changes nothing",
      async run(t) {
        const id = await createNote(t, "Keep", "original");
        const ok = await t.request(
          `/v1/notes/${id}`,
          send("PATCH", { title: "Keep2", body: "second", expected_version: 1 }),
        );
        assertEqual(ok.status, 200, "first patch status");
        const stale = await t.request(
          `/v1/notes/${id}`,
          send("PATCH", { title: "Lost", body: "lost", expected_version: 1 }),
        );
        assertEqual(stale.status, 409, "stale status");
        assertEqual(await errorCode(stale), "VERSION_CONFLICT", "error code");
        const ahead = await t.request(
          `/v1/notes/${id}`,
          send("PATCH", { title: "Lost", body: "lost", expected_version: 7 }),
        );
        assertEqual(ahead.status, 409, "future version status");
        const got = await t.request(`/v1/notes/${id}`);
        assertEqual(
          await got.json(),
          { id, title: "Keep2", body: "second", version: 2 },
          "note after conflicts",
        );
      },
    },
    {
      name: "PATCH on an unknown id returns 404 NOTE_NOT_FOUND",
      async run(t) {
        const res = await t.request(
          `/v1/notes/${MISSING_ID}`,
          send("PATCH", { title: "x", body: "y", expected_version: 1 }),
        );
        assertEqual(res.status, 404, "status");
        assertEqual(await errorCode(res), "NOTE_NOT_FOUND", "error code");
      },
    },
    {
      name: "PATCH with an invalid body returns 400 VALIDATION_ERROR and changes nothing",
      async run(t) {
        const id = await createNote(t, "Stay", "same");
        const bad: unknown[] = [
          { title: "", body: "x", expected_version: 1 },
          { title: "x", body: "y" },
          { title: "x", body: "y", expected_version: "1" },
          { title: "x", body: "b".repeat(2001), expected_version: 1 },
        ];
        for (const payload of bad) {
          const res = await t.request(`/v1/notes/${id}`, send("PATCH", payload));
          assertEqual(res.status, 400, "status");
          assertEqual(await errorCode(res), "VALIDATION_ERROR", "error code");
        }
        const got = await t.request(`/v1/notes/${id}`);
        assertEqual(await got.json(), { id, title: "Stay", body: "same", version: 1 }, "note");
      },
    },
    {
      name: "GET /v1/notes lists items without body, sorted by title then id",
      async run(t) {
        const ids: string[] = [];
        for (const title of ["pear", "Zed", "apple", "same", "same", "same"]) {
          ids.push(await createNote(t, title, "text"));
        }
        const res = await t.request("/v1/notes");
        assertEqual(res.status, 200, "status");
        const body = (await res.json()) as {
          items?: { id: string; title: string; version: number; body?: unknown }[];
        };
        const items = body.items ?? [];
        assertEqual(
          items.map((i) => i.title),
          ["Zed", "apple", "pear", "same", "same", "same"],
          "titles",
        );
        assertEqual(
          items.slice(3).map((i) => i.id),
          ids.slice(3).sort(),
          "ids of equal titles",
        );
        assertEqual(Object.keys(items[0] ?? {}).sort(), ["id", "title", "version"], "item fields");
      },
    },
    {
      name: "GET /v1/notes?q= keeps only titles containing q (case-sensitive)",
      async run(t) {
        for (const title of ["Shopping list", "shopping ideas", "Work", "Big Shop"]) {
          await createNote(t, title);
        }
        assertEqual(
          await listTitles(t, "?q=hop"),
          ["Big Shop", "Shopping list", "shopping ideas"],
          "q=hop",
        );
        assertEqual(await listTitles(t, "?q=Shop"), ["Big Shop", "Shopping list"], "q=Shop");
        assertEqual(await listTitles(t, "?q=nothing"), [], "q=nothing");
        assertEqual((await listTitles(t)).length, 4, "no q lists all");
      },
    },
  ],
};

export default tasks;
