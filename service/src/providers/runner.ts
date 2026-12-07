// Runs md-wingman's tasks on a model API from this directory, in place of
// the Agent SDK runner. Same tasks, instructions, schemas and clean-up
// (tasks.ts); only how the model is reached differs.

import type { Logger } from "../log";
import type { RunInput, Runner, RunResult } from "../runner";
import { buildPrompt, TASKS, type TaskSpec, taskPrompt } from "../tasks";
import { type ModelApi, ProviderError } from "./api";

export interface NativeSetup {
  model: string;
  /** False keeps the provider's web search off, for every task. */
  webSearch: boolean;
}

export const makeNativeRunner =
  (api: ModelApi, setup: NativeSetup, log: Logger): Runner =>
  async ({ id = "?", task, text, context, signal, onDelta, onStatus }: RunInput): Promise<RunResult> => {
    const spec = TASKS[task];
    const webSearch = setup.webSearch && spec.tools.includes("WebSearch");
    log.debug(`task ${id}: ${api.name}, model ${setup.model}, web search ${webSearch ? "on" : "off"}`);
    onStatus(webSearch ? "Searching the web" : "Working");
    const started = Date.now();
    const reply = await api.complete({
      model: setup.model,
      system: taskPrompt(spec, webSearch),
      prompt: buildPrompt(text, context),
      schema: spec.schema && { name: task, schema: spec.schema },
      webSearch,
      signal,
    });
    if (signal.aborted) throw new Error("cancelled");
    const tokens = reply.tokens ? `, tokens in ${reply.tokens.input}, out ${reply.tokens.output}` : "";
    log.info(`task ${id}: ${api.name} replied in ${Date.now() - started}ms, ${reply.searches} web searches${tokens}`);
    const result = nativeResult(reply.text, spec, api.name);
    if (!spec.schema) onDelta(result.text);
    return result;
  };

/** Turns a model's reply text into the task's reply. */
export function nativeResult(text: string, spec: Pick<TaskSpec, "schema" | "tidy">, name: string): RunResult {
  if (!spec.schema) return { text };
  let parsed: unknown;
  try {
    parsed = JSON.parse(unfenced(text));
  } catch {
    throw new ProviderError(`${name} didn't return a structured reply`);
  }
  if (typeof parsed !== "object" || parsed === null)
    throw new ProviderError(`${name} didn't return a structured reply`);
  const data = spec.tidy ? spec.tidy(parsed) : parsed;
  const summary = (data as { summary?: unknown }).summary;
  return { text: typeof summary === "string" ? summary : "", data };
}

/** JSON without the Markdown code fence some models put around it. */
function unfenced(text: string): string {
  const fenced = /^\s*```(?:json)?\s*\n([\s\S]*?)\n\s*```\s*$/.exec(text);
  return fenced?.[1] ?? text;
}
