type Note = { id: string; text: string };
const notes: Table<Note> = table("notes");

// Each test gets a fresh in-memory database: both insert the same id.
function testInsertOnce(db: Db): Check[] {
  const saved = db.insert(notes, { id: "n1", text: "a" });
  return [assertEqual(saved.kind, "ok"), assertEqual(db.all(notes).length, 1)];
}
function testInsertAgain(db: Db): Check[] {
  const saved = db.insert(notes, { id: "n1", text: "b" });
  return [assertEqual(saved.kind, "ok"), assertEqual(db.findBy(notes, "text", "b").length, 1)];
}
