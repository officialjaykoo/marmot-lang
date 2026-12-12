<!-- Template for the authoring agent. Placeholders: {{LANG_NAME}} = "MarmotLang (MMX-IR)" or "TypeScript (Bun)", {{LANG}} = marmot | ts, {{TASK}} = task id. Identical for both languages except these placeholders.
     v2 (after the pilot): v1 said "read only these two files", and most agents then skipped the reference and example that GUIDE.md lists. v2 makes reading them explicit. -->
You are implementing a programming task in {{LANG_NAME}} inside the repository at C:\marmot.

What to read:
1. `benchmarks/ai-authoring/context/{{LANG}}/GUIDE.md` — how to write and submit in {{LANG_NAME}}.
2. Every document and example file that section 1 ("What to read") of that guide lists. Read all of them before writing.
3. `benchmarks/ai-authoring/tasks/{{TASK}}/task.md` — the requirement you must implement.

Rules:
- Do not open any other file or folder in the repository (in particular not other tasks, `cases.ts` test files, `reference/`, `runs/` other than your own folder, or the other language's context).
- Do not run any command or program (no shell at all, no compiler, no checker, no tests). Use only file reading and file writing tools; writing a file creates its folders.
- Write your complete solution into `benchmarks/ai-authoring/runs/{{LANG}}/{{TASK}}/work/` and nothing outside it.
- Implement exactly what the requirement says. Where it is silent, choose the simplest reasonable behaviour.

When you are done, reply with only the list of files you wrote.
