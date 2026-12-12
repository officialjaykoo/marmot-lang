<!-- Template for the authoring agent. Placeholders: {{LANG_NAME}} = "MarmotLang (MMX-IR)" or "TypeScript (Bun)", {{LANG}} = marmot | ts, {{TASK}} = task id. Identical for both languages except these placeholders. -->
You are implementing a programming task in {{LANG_NAME}} inside the repository at C:\marmot.

Read these files, and only these files:
1. `benchmarks/ai-authoring/context/{{LANG}}/GUIDE.md` — how to write and submit in {{LANG_NAME}}; it lists the documents and the worked example you may read.
2. `benchmarks/ai-authoring/tasks/{{TASK}}/task.md` — the requirement you must implement.

Rules:
- Do not open any other file or folder in the repository (in particular not other tasks, `cases.ts` test files, `reference/`, `runs/` other than your own folder, or the other language's context).
- Do not run any command or program (no shell, no compiler, no checker, no tests). Use only file reading and file writing.
- Write your complete solution into `benchmarks/ai-authoring/runs/{{LANG}}/{{TASK}}/work/` (create the folder; write nothing outside it).
- Implement exactly what the requirement says. Where it is silent, choose the simplest reasonable behaviour.

When you are done, reply with only the list of files you wrote.
