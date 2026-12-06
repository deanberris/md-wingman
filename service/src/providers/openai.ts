// OpenAI, through the Responses API: structured outputs for the reply and
// OpenAI's own web search tool for fact-checks and references.
// https://developers.openai.com/api/docs/guides/structured-outputs
// https://developers.openai.com/api/docs/guides/tools-web-search

import { type ApiAccess, type ModelApi, type ModelRequest, ProviderError, postJson } from "./api";

export const OPENAI_URL = "https://api.openai.com/v1";

/** The request body for one task. */
export function openaiBody(request: ModelRequest): Record<string, unknown> {
  return {
    model: request.model,
    instructions: request.system,
    input: request.prompt,
    // The passage isn't kept on OpenAI's side for later retrieval.
    store: false,
    ...(request.webSearch && { tools: [{ type: "web_search" }] }),
    ...(request.schema && {
      text: {
        format: { type: "json_schema", name: request.schema.name, schema: request.schema.schema, strict: true },
      },
    }),
  };
}

interface OutputItem {
  type?: string;
  content?: Array<{ type?: string; text?: string; refusal?: string }>;
}

export function openai(access: ApiAccess): ModelApi {
  const name = "OpenAI";
  return {
    name,
    async complete(request) {
      const headers = { Authorization: `Bearer ${access.apiKey}` };
      const reply = await postJson(name, access, "/responses", headers, openaiBody(request), request.signal);
      const output = (Array.isArray(reply.output) ? reply.output : []) as OutputItem[];
      const parts = output.filter((item) => item.type === "message").flatMap((item) => item.content ?? []);
      const refusal = parts.find((part) => part.type === "refusal");
      if (refusal) throw new ProviderError(`${name} declined: ${refusal.refusal ?? "no reason given"}`);
      if (reply.status === "incomplete") {
        const reason = (reply.incomplete_details as { reason?: string } | undefined)?.reason;
        throw new ProviderError(`${name} stopped before finishing (${reason ?? "no reason given"})`);
      }
      const usage = reply.usage as { input_tokens?: number; output_tokens?: number } | undefined;
      return {
        text: parts
          .filter((part) => part.type === "output_text")
          .map((part) => part.text ?? "")
          .join(""),
        searches: output.filter((item) => item.type === "web_search_call").length,
        tokens: usage && { input: usage.input_tokens ?? 0, output: usage.output_tokens ?? 0 },
      };
    },
  };
}
