// Picks the adapter for a language and loads a task's judging cases.
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { prepareMarmot } from "./adapter-marmot.ts";
import { prepareTs } from "./adapter-ts.ts";
import type { TaskCases } from "./types.ts";
import { AI_DIR, type Lang, type Prepared, isRecord } from "./util.ts";

export function prepareLang(lang: Lang, submissionDir: string, workDir: string): Promise<Prepared> {
  return lang === "marmot"
    ? prepareMarmot(submissionDir, workDir)
    : prepareTs(submissionDir, workDir);
}

function isTaskCases(v: unknown): v is TaskCases {
  return isRecord(v) && typeof v.taskId === "string" && Array.isArray(v.cases);
}

export async function loadCases(taskId: string): Promise<TaskCases> {
  const file = resolve(AI_DIR, "tasks", taskId, "cases.ts");
  const mod: unknown = await import(pathToFileURL(file).href);
  if (!isRecord(mod) || !isTaskCases(mod.default)) {
    throw new Error(`tasks/${taskId}/cases.ts must default-export a TaskCases object`);
  }
  return mod.default;
}
