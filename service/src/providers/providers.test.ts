import { expect, test } from "bun:test";
import { silent } from "../log";
import type { RunInput } from "../runner";
import { NO_WEB_SEARCH, TASKS } from "../tasks";
import { type ApiAccess, httpProblem, type ModelApi, type ModelRequest } from "./api";
import { GEMINI_API_REVISION, gemini } from "./gemini";
import { openai } from "./openai";
import { makeNativeRunner, nativeResult } from "./runner";

interface Sent {
  url: string;
  headers: Record<string, string>;
  body: Record<string, unknown>;
}

/** An API access whose `fetch` records the request and answers with `reply`. */
function access(reply: unknown, status = 200): { access: ApiAccess; sent: Sent[] } {
  const sent: Sent[] = [];
  const fake = async (url: string | URL | Request, init?: RequestInit) => {
    sent.push({
      url: String(url),
      headers: init?.headers as Record<string, string>,
      body: JSON.parse(String(init?.body)),
    });
    return new Response(JSON.stringify(reply), { status });
  };
  return { access: { apiKey: "the-key", baseUrl: "https://api.test/v1", fetch: fake as typeof fetch }, sent };
}

const request = (over: Partial<ModelRequest> = {}): ModelRequest => ({
  model: "a-model",
  system: "Fact-check the passage.",
  prompt: "<passage>\nThe moon is 384,400 km away.\n</passage>",
  schema: { name: "fact_check", schema: TASKS.fact_check.schema ?? {} },
  webSearch: true,
  signal: new AbortController().signal,
  ...over,
});

const edits = { summary: "One fix.", edits: [{ original: "teh", replacement: "the", reason: "typo" }] };

test("OpenAI gets the schema, its web search tool and only its own key", async () => {
  const { access: a, sent } = access({
    status: "completed",
    output: [
      { type: "web_search_call", action: { type: "search", query: "moon distance" } },
      { type: "message", content: [{ type: "output_text", text: JSON.stringify(edits) }] },
    ],
    usage: { input_tokens: 10, output_tokens: 5 },
  });
  const reply = await openai(a).complete(request());
  expect(reply).toEqual({ text: JSON.stringify(edits), searches: 1, tokens: { input: 10, output: 5 } });
  expect(sent[0]?.url).toBe("https://api.test/v1/responses");
  expect(sent[0]?.headers).toEqual({ "Content-Type": "application/json", Authorization: "Bearer the-key" });
  expect(sent[0]?.body).toMatchObject({
    model: "a-model",
    instructions: "Fact-check the passage.",
    store: false,
    tools: [{ type: "web_search" }],
    text: { format: { type: "json_schema", name: "fact_check", strict: true } },
  });
});

test("OpenAI is given no tools when the task doesn't search", async () => {
  const { access: a, sent } = access({ status: "completed", output: [] });
  await openai(a).complete(request({ webSearch: false }));
  expect(sent[0]?.body.tools).toBeUndefined();
});

test("an OpenAI refusal or a cut-off reply is reported in words", async () => {
  const refused = access({ output: [{ type: "message", content: [{ type: "refusal", refusal: "I can't." }] }] });
  await expect(openai(refused.access).complete(request())).rejects.toThrow("OpenAI declined: I can't.");
  const cut = access({ status: "incomplete", incomplete_details: { reason: "max_output_tokens" }, output: [] });
  await expect(openai(cut.access).complete(request())).rejects.toThrow(
    /stopped before finishing \(max_output_tokens\)/,
  );
});

test("Gemini gets the schema, Google Search and only its own key", async () => {
  const { access: a, sent } = access({
    status: "completed",
    steps: [
      { type: "google_search_call", arguments: { queries: ["moon distance"] } },
      { type: "model_output", content: [{ type: "text", text: JSON.stringify(edits) }] },
    ],
    usage: { total_input_tokens: 7, total_output_tokens: 20 },
  });
  const reply = await gemini(a).complete(request());
  expect(reply).toEqual({ text: JSON.stringify(edits), searches: 1, tokens: { input: 7, output: 20 } });
  expect(sent[0]?.url).toBe("https://api.test/v1/interactions");
  expect(sent[0]?.headers).toEqual({
    "Content-Type": "application/json",
    "x-goog-api-key": "the-key",
    "Api-Revision": GEMINI_API_REVISION,
  });
  expect(sent[0]?.body).toMatchObject({
    model: "a-model",
    system_instruction: "Fact-check the passage.",
    store: false,
    tools: [{ type: "google_search" }, { type: "url_context" }],
    response_format: { type: "text", mime_type: "application/json" },
  });
});

test("a Gemini interaction that didn't complete says why", async () => {
  const failed = access({ status: "failed", errors: [{ code: "x", message: "quota exceeded" }] });
  await expect(gemini(failed.access).complete(request())).rejects.toThrow(
    "Gemini stopped before finishing (quota exceeded)",
  );
});

test("HTTP errors tell the writer what to do", async () => {
  const refused = access({ error: { message: "Incorrect API key provided" } }, 401);
  await expect(openai(refused.access).complete(request())).rejects.toThrow(/didn't accept the API key.*Model Provider/);
  expect(httpProblem("Gemini", 404, "").message).toContain("doesn't know that model");
  expect(httpProblem("Gemini", 429, "").message).toContain("rate limit");
  expect(httpProblem("OpenAI", 500, "x".repeat(900)).message.length).toBeLessThan(400);
});

/** A model API that records its requests and answers with `text`. */
function scripted(text: string): { api: ModelApi; requests: ModelRequest[] } {
  const requests: ModelRequest[] = [];
  const api: ModelApi = {
    name: "OpenAI",
    complete: async (r) => {
      requests.push(r);
      return { text, searches: 0 };
    },
  };
  return { api, requests };
}

const run = (task: RunInput["task"]): RunInput & { statuses: string[] } => {
  const statuses: string[] = [];
  return {
    task,
    text: "Their going to teh shop in 1999.",
    signal: new AbortController().signal,
    onDelta: () => {},
    onStatus: (s) => statuses.push(s),
    statuses,
  };
};

test("a copy-edit runs without web search and is tidied like Claude's", async () => {
  const changed = { original: "1999", replacement: "1998", reason: "wrong year" };
  const { api, requests } = scripted(JSON.stringify({ summary: "Two fixes.", edits: [...edits.edits, changed] }));
  const runner = makeNativeRunner(api, { model: "a-model", webSearch: true }, silent);
  const result = await runner(run("copy_edit"));
  expect(requests[0]).toMatchObject({ model: "a-model", webSearch: false, system: TASKS.copy_edit.systemPrompt });
  expect(requests[0]?.schema?.name).toBe("copy_edit");
  // The edit that changes a number is dropped, as on the Claude path.
  expect((result.data as typeof edits).edits).toEqual(edits.edits);
  expect(result.text).toContain("Two fixes.");
});

test("a fact-check searches the web, unless search is turned off", async () => {
  const reply = JSON.stringify({ summary: "Holds up.", claims: [] });
  const on = scripted(reply);
  const input = run("fact_check");
  await makeNativeRunner(on.api, { model: "m", webSearch: true }, silent)(input);
  expect(on.requests[0]?.webSearch).toBe(true);
  expect(on.requests[0]?.system).not.toContain(NO_WEB_SEARCH);
  expect(input.statuses).toEqual(["Searching the web"]);

  const off = scripted(reply);
  await makeNativeRunner(off.api, { model: "m", webSearch: false }, silent)(run("fact_check"));
  expect(off.requests[0]?.webSearch).toBe(false);
  expect(off.requests[0]?.system).toContain(NO_WEB_SEARCH);
});

test("a reply that isn't the structured one is reported, fenced JSON is accepted", () => {
  const spec = { schema: TASKS.copy_edit.schema };
  expect(() => nativeResult("Sure! Here you go.", spec, "Gemini")).toThrow("Gemini didn't return a structured reply");
  expect(nativeResult(`\`\`\`json\n${JSON.stringify(edits)}\n\`\`\``, spec, "Gemini").data).toEqual(edits);
});
