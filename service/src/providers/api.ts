// The provider layer: model APIs that md-wingman calls directly over HTTPS,
// without Claude Code. OpenAI and Gemini don't speak Anthropic's Messages
// API, so Claude Code can't be pointed at them; these adapters send each
// task as one request in the provider's own format instead.
//
// Nothing in this directory imports the Agent SDK or starts a process, and
// an adapter is given only its own provider's key. That is what keeps the
// Claude sign-in away from these providers: it is never read here at all.
// It also means the layer can run anywhere `fetch` does.

/** One task, as a model API sees it. */
export interface ModelRequest {
  model: string;
  /** The task's instructions. */
  system: string;
  /** The passage and its context. */
  prompt: string;
  /** The reply must be JSON matching this schema. */
  schema?: { name: string; schema: Record<string, unknown> };
  /** Let the model search the web and read pages, with the provider's own tools. */
  webSearch: boolean;
  signal: AbortSignal;
}

export interface ModelReply {
  /** The reply's text: JSON when the request had a schema. */
  text: string;
  /** How many web searches the provider reported, for the log. */
  searches: number;
  /** Tokens in and out, when the provider reported them. */
  tokens?: { input: number; output: number };
}

/** A model API that can run a task in one request. */
export interface ModelApi {
  /** Shown to the writer, such as "OpenAI". */
  name: string;
  complete(request: ModelRequest): Promise<ModelReply>;
}

/** How an adapter reaches its API. Tests pass their own `fetch`. */
export interface ApiAccess {
  apiKey: string;
  /** The API's base URL, such as https://api.openai.com/v1. */
  baseUrl: string;
  fetch?: typeof fetch;
}

/** A failure the writer can act on, already in plain words. */
export class ProviderError extends Error {}

/**
 * What to tell the writer when a provider answers with an HTTP error.
 * `detail` is the provider's own message, shortened: it can be long.
 */
export function httpProblem(name: string, status: number, detail: string): ProviderError {
  const said = detail.trim() ? ` ${name} said: ${detail.trim().slice(0, 300)}` : "";
  if (status === 401 || status === 403) {
    return new ProviderError(
      `${name} didn't accept the API key. Check it in Assistant ▸ Model Provider…, then try again.${said}`,
    );
  }
  if (status === 404) {
    return new ProviderError(`${name} doesn't know that model. Check its name in Assistant ▸ Model Provider….${said}`);
  }
  if (status === 429) {
    return new ProviderError(`${name} is turning requests down: a rate limit, or the account is out of credit.${said}`);
  }
  return new ProviderError(`${name} returned an error (HTTP ${status}).${said}`);
}

/** POSTs JSON and returns the parsed reply, or throws a `ProviderError`. */
export async function postJson(
  name: string,
  access: ApiAccess,
  path: string,
  headers: Record<string, string>,
  body: unknown,
  signal: AbortSignal,
): Promise<Record<string, unknown>> {
  const send = access.fetch ?? fetch;
  let response: Response;
  try {
    response = await send(`${access.baseUrl}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json", ...headers },
      body: JSON.stringify(body),
      signal,
    });
  } catch (err) {
    if (signal.aborted) throw new Error("cancelled");
    throw new ProviderError(`Couldn't reach ${name}: ${err instanceof Error ? err.message : String(err)}`);
  }
  const raw = await response.text();
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    parsed = undefined;
  }
  if (!response.ok) throw httpProblem(name, response.status, errorMessage(parsed));
  if (typeof parsed !== "object" || parsed === null) throw new ProviderError(`${name} sent a reply that isn't JSON`);
  return parsed as Record<string, unknown>;
}

/** The message in an error body: `{ error: { message } }` or `{ error: "…" }`. */
function errorMessage(body: unknown): string {
  const error = (body as { error?: unknown } | undefined)?.error;
  if (typeof error === "string") return error;
  const message = (error as { message?: unknown } | undefined)?.message;
  return typeof message === "string" ? message : "";
}
