// Gemini, through the Interactions API: a JSON schema for the reply, and
// Google Search grounding plus URL context for fact-checks and references.
// Combining a schema with those tools needs a Gemini 3 or later model.
// https://aistudio.google.com/docs/structured-output
// https://aistudio.google.com/docs/google-search

import { type ApiAccess, type ModelApi, type ModelRequest, ProviderError, postJson } from "./api";

export const GEMINI_URL = "https://generativelanguage.googleapis.com/v1beta";

/** The API revision these request and reply shapes were written against. */
export const GEMINI_API_REVISION = "2026-05-20";

/** The request body for one task. */
export function geminiBody(request: ModelRequest): Record<string, unknown> {
  return {
    model: request.model,
    system_instruction: request.system,
    input: request.prompt,
    // The passage isn't kept on Google's side for later retrieval.
    store: false,
    ...(request.webSearch && { tools: [{ type: "google_search" }, { type: "url_context" }] }),
    ...(request.schema && {
      response_format: { type: "text", mime_type: "application/json", schema: request.schema.schema },
    }),
  };
}

interface Step {
  type?: string;
  content?: Array<{ type?: string; text?: string }>;
}

export function gemini(access: ApiAccess): ModelApi {
  const name = "Gemini";
  return {
    name,
    async complete(request) {
      const headers = { "x-goog-api-key": access.apiKey, "Api-Revision": GEMINI_API_REVISION };
      const reply = await postJson(name, access, "/interactions", headers, geminiBody(request), request.signal);
      if (reply.status !== "completed") {
        const errors = (Array.isArray(reply.errors) ? reply.errors : []) as Array<{ message?: string }>;
        const why = errors[0]?.message ?? `status ${String(reply.status)}`;
        throw new ProviderError(`${name} stopped before finishing (${why})`);
      }
      const steps = (Array.isArray(reply.steps) ? reply.steps : []) as Step[];
      const usage = reply.usage as { total_input_tokens?: number; total_output_tokens?: number } | undefined;
      return {
        text: steps
          .filter((step) => step.type === "model_output")
          .flatMap((step) => step.content ?? [])
          .filter((part) => part.type === "text")
          .map((part) => part.text ?? "")
          .join(""),
        searches: steps.filter((step) => step.type === "google_search_call").length,
        tokens: usage && { input: usage.total_input_tokens ?? 0, output: usage.total_output_tokens ?? 0 },
      };
    },
  };
}
