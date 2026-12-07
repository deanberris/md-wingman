// Which credential, and which model server, Claude Code uses for the
// service's requests.
//
// - "subscription" (the default): Claude Code uses the login from `claude`
//   (or a CLAUDE_CODE_OAUTH_TOKEN from `claude setup-token`), so usage counts
//   against the user's Claude plan. API keys are removed from the environment,
//   so a key that happens to be set can't quietly switch billing to the API.
// - "api_key": Claude Code uses ANTHROPIC_API_KEY and bills the Claude API.
//   Subscription tokens are removed so the key is what gets used.
// - "provider": another model. Either Claude Code talks to an
//   Anthropic-compatible endpoint, such as OpenRouter or a local model server
//   (Ollama, LM Studio), or, for OpenAI and Gemini, the service calls the
//   provider's own API itself and Claude Code isn't used at all (see
//   providers/). `providerFromEnv` lists the variables it reads.
//
// Choose with WINGMAN_AUTH=subscription, api_key or provider.

export type AuthMode = "subscription" | "api_key" | "provider";

/** Variables that make Claude Code bill an API account instead of the plan. */
const API_CREDENTIAL_VARS = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_FOUNDRY_API_KEY"];

/** Variables that carry a subscription login. */
const SUBSCRIPTION_CREDENTIAL_VARS = ["CLAUDE_CODE_OAUTH_TOKEN"];

/** Variables that send Claude Code to Bedrock, Vertex or Foundry instead. */
const CLOUD_PROVIDER_VARS = ["CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"];

/**
 * Sent as the token when a provider needs none (most local servers). Claude
 * Code must always have one: without it, it would fall back to the user's
 * Claude login and send that to the provider's URL.
 */
export const NO_TOKEN = "md-wingman-no-token";

/**
 * Which API a provider speaks. "anthropic" is Anthropic's Messages API, which
 * Claude Code is pointed at; the others are called directly (see providers/).
 */
export type ProviderApi = "anthropic" | "openai" | "gemini";

/** The APIs the service calls itself, with their names and usual base URLs. */
export const DIRECT_APIS: Record<Exclude<ProviderApi, "anthropic">, { name: string; baseUrl: string }> = {
  openai: { name: "OpenAI", baseUrl: "https://api.openai.com/v1" },
  gemini: { name: "Gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta" },
};

/** Another model provider: an endpoint for Claude Code, or an API called directly. */
export interface Provider {
  api: ProviderApi;
  /** Shown to the writer, such as "OpenRouter". */
  name: string;
  /**
   * The base URL. For Claude Code, without `/v1`, such as
   * https://openrouter.ai/api; for a direct API, with its version.
   */
  baseUrl: string;
  /** The API key or token, if the provider needs one. */
  token?: string;
  /** The model for the tasks, in the provider's own naming. */
  model: string;
  /** The model for Claude Code's quick background calls; `model` if unset. */
  fastModel?: string;
  /**
   * Whether tasks may search the web: with Anthropic's server-side tool on an
   * endpoint for Claude Code, or the provider's own search on a direct API.
   */
  webSearch: boolean;
}

export function authModeFromEnv(env: NodeJS.ProcessEnv = process.env): AuthMode {
  const value = (env.WINGMAN_AUTH ?? "subscription").trim().toLowerCase().replace("-", "_");
  if (value === "subscription" || value === "api_key" || value === "provider") return value;
  throw new Error(`WINGMAN_AUTH must be "subscription", "api_key" or "provider", not "${env.WINGMAN_AUTH}"`);
}

/**
 * Reads the provider for "provider" mode:
 *
 * - WINGMAN_PROVIDER_API: anthropic (the default: an Anthropic-compatible
 *   endpoint for Claude Code), openai or gemini (called directly)
 * - WINGMAN_PROVIDER_URL: the base URL (required for anthropic; openai and
 *   gemini have their own)
 * - WINGMAN_MODEL: the model (required)
 * - WINGMAN_FAST_MODEL: the model for background calls (optional)
 * - WINGMAN_PROVIDER_TOKEN: the API key or token (optional for local
 *   servers, required for openai and gemini)
 * - WINGMAN_PROVIDER_NAME: a name to show (optional)
 * - WINGMAN_WEB_SEARCH=0: the endpoint has no web search tool
 */
export function providerFromEnv(env: NodeJS.ProcessEnv = process.env): Provider {
  const api = providerApiFromEnv(env);
  const direct = api === "anthropic" ? undefined : DIRECT_APIS[api];
  const baseUrl = env.WINGMAN_PROVIDER_URL?.trim() || direct?.baseUrl || "";
  if (!baseUrl) throw new Error("WINGMAN_AUTH=provider needs WINGMAN_PROVIDER_URL, the provider's base URL");
  let url: URL;
  try {
    url = new URL(baseUrl);
  } catch {
    throw new Error(`WINGMAN_PROVIDER_URL isn't a URL: ${baseUrl}`);
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") {
    throw new Error(`WINGMAN_PROVIDER_URL must be an http or https URL, not ${baseUrl}`);
  }
  const model = env.WINGMAN_MODEL?.trim() ?? "";
  if (!model) throw new Error("WINGMAN_AUTH=provider needs WINGMAN_MODEL, the provider's name for the model");
  const token = env.WINGMAN_PROVIDER_TOKEN?.trim() || undefined;
  if (direct && !token) {
    throw new Error(`WINGMAN_PROVIDER_API=${api} needs WINGMAN_PROVIDER_TOKEN, the ${direct.name} API key`);
  }
  return {
    api,
    name: env.WINGMAN_PROVIDER_NAME?.trim() || direct?.name || url.host,
    baseUrl: baseUrl.replace(/\/+$/, ""),
    token,
    model,
    fastModel: env.WINGMAN_FAST_MODEL?.trim() || undefined,
    webSearch: env.WINGMAN_WEB_SEARCH?.trim() !== "0",
  };
}

function providerApiFromEnv(env: NodeJS.ProcessEnv): ProviderApi {
  const value = (env.WINGMAN_PROVIDER_API ?? "anthropic").trim().toLowerCase();
  if (value === "anthropic" || value === "openai" || value === "gemini") return value;
  throw new Error(`WINGMAN_PROVIDER_API must be "anthropic", "openai" or "gemini", not "${env.WINGMAN_PROVIDER_API}"`);
}

/** The environment to start Claude Code with, for the given mode. */
export function claudeEnv(
  mode: AuthMode,
  env: NodeJS.ProcessEnv = process.env,
  provider?: Provider,
): Record<string, string | undefined> {
  const out: Record<string, string | undefined> = { ...env };
  // The app's own settings for the provider aren't for Claude Code.
  delete out.WINGMAN_PROVIDER_TOKEN;
  if (mode === "provider") {
    if (!provider) throw new Error("provider mode needs a provider");
    // A direct API's key must never reach Claude Code, nor Claude Code it.
    if (provider.api !== "anthropic") throw new Error(`${provider.name} is called directly, not through Claude Code`);
    for (const name of [...API_CREDENTIAL_VARS, ...SUBSCRIPTION_CREDENTIAL_VARS, ...CLOUD_PROVIDER_VARS]) {
      delete out[name];
    }
    const fast = provider.fastModel ?? provider.model;
    Object.assign(out, {
      ANTHROPIC_BASE_URL: provider.baseUrl,
      // Sent as a bearer token, which is what OpenRouter and local servers
      // expect. The API key must be present and empty, or Claude Code may
      // go back to the Claude login.
      ANTHROPIC_AUTH_TOKEN: provider.token ?? NO_TOKEN,
      ANTHROPIC_API_KEY: "",
      ANTHROPIC_MODEL: provider.model,
      ANTHROPIC_DEFAULT_OPUS_MODEL: provider.model,
      ANTHROPIC_DEFAULT_SONNET_MODEL: provider.model,
      ANTHROPIC_DEFAULT_HAIKU_MODEL: fast,
      CLAUDE_CODE_SUBAGENT_MODEL: provider.model,
    });
    return out;
  }
  const remove = mode === "subscription" ? API_CREDENTIAL_VARS : SUBSCRIPTION_CREDENTIAL_VARS;
  for (const name of remove) delete out[name];
  if (mode === "api_key" && !out.ANTHROPIC_API_KEY) {
    throw new Error("WINGMAN_AUTH=api_key needs ANTHROPIC_API_KEY to be set");
  }
  return out;
}
