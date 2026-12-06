// Entry point for the md-wingman assistant service.
//
// Usage: wingman-service --socket <path>
//
// The app starts this process and stops it when it quits. Logs go to stderr
// as "LEVEL message" lines, which the app writes to its log file (see log.ts).
// Set WINGMAN_FAKE=1 to answer with canned replies instead of calling Claude.
// WINGMAN_AUTH picks the sign-in mode: subscription (default), api_key, or
// provider for another model: an Anthropic-compatible endpoint, or OpenAI or
// Gemini called directly (see auth.ts and providers/).

import { type AuthMode, authModeFromEnv, type Provider, providerFromEnv } from "./auth";
import { resolveClaudePath } from "./claudePath";
import { log } from "./log";
import type { ModelApi } from "./providers/api";
import { gemini } from "./providers/gemini";
import { openai } from "./providers/openai";
import { makeNativeRunner } from "./providers/runner";
import { fakeRunner, makeAgentRunner, type Runner } from "./runner";
import { SERVICE_VERSION, startServer } from "./server";

function argValue(name: string): string | undefined {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : undefined;
}

/** The API to call directly, when the provider isn't one for Claude Code. */
function directApi(provider: Provider | undefined): ModelApi | undefined {
  if (!provider || provider.api === "anthropic") return undefined;
  const access = { apiKey: provider.token ?? "", baseUrl: provider.baseUrl };
  return provider.api === "openai" ? openai(access) : gemini(access);
}

/** The Agent SDK runner, or the direct one for OpenAI and Gemini. */
function makeRunner(auth: AuthMode, provider: Provider | undefined): Runner {
  const api = directApi(provider);
  if (!api || !provider) return makeAgentRunner(auth, undefined, log, provider);
  return makeNativeRunner(api, { model: provider.model, webSearch: provider.webSearch }, log);
}

const socketPath = argValue("--socket");
if (!socketPath) {
  console.error("usage: wingman-service --socket <path>");
  process.exit(2);
}

log.info(
  `wingman-service ${SERVICE_VERSION} starting: pid ${process.pid}, bun ${Bun.version}, ${process.platform}/${process.arch}, log level ${log.level}${log.includeText ? ", logging document text" : ""}`,
);
const fake = process.env.WINGMAN_FAKE === "1";
if (fake) log.warn("WINGMAN_FAKE=1: using canned replies, not Claude");
if (process.env.WINGMAN_MODEL) log.info(`model: ${process.env.WINGMAN_MODEL}`);

let auth: AuthMode;
let provider: Provider | undefined;
let runner: Runner;
try {
  auth = authModeFromEnv();
  if (auth === "provider") provider = providerFromEnv();
  runner = fake ? fakeRunner : makeRunner(auth, provider);
} catch (err) {
  log.error(err instanceof Error ? err.message : String(err));
  process.exit(2);
}
log.info(`sign-in mode: ${auth}`);
if (provider) {
  log.info(
    `model provider: ${provider.name} (${provider.api === "anthropic" ? "through Claude Code" : "called directly"}) at ${provider.baseUrl}, model ${provider.model}, fast model ${provider.fastModel ?? provider.model}, ${provider.token ? "with" : "without"} a token, web search ${provider.webSearch ? "on" : "off"}`,
  );
}
if (!fake && !directApi(provider)) {
  try {
    log.info(`Claude Code: ${resolveClaudePath() ?? "the Agent SDK's bundled copy"}`);
  } catch (err) {
    // Not fatal here: each task reports it to the writer.
    log.error(err instanceof Error ? err.message : String(err));
  }
}

const server = startServer({
  socketPath,
  runner,
  auth,
  provider: provider && { name: provider.name, model: provider.model },
  log,
  onShutdown: () => shutdown("the app asked"),
});

function shutdown(reason = "asked to") {
  log.info(`shutting down (${reason})`);
  server.stop();
  process.exit(0);
}

process.on("SIGTERM", () => shutdown("SIGTERM"));
process.on("SIGINT", () => shutdown("SIGINT"));
process.on("uncaughtException", (err) => {
  log.fatal(`wingman-service crashed: ${err.stack ?? err}`);
  process.exit(1);
});
process.on("unhandledRejection", (err) =>
  log.error(`unhandled rejection: ${err instanceof Error ? (err.stack ?? err.message) : String(err)}`),
);

// If the app dies without stopping us, our stdin closes: exit too, so no
// orphaned service is left running.
process.stdin.on("end", () => shutdown("the app went away"));
process.stdin.resume();
