# Design: md-wingman for iPhone and iPad

Status: proposal, 6 December 2026. Nothing here is built. Prices and terms were checked on that date.

## Summary

The iPhone and iPad app is a stand-alone editor that calls a model provider directly with the writer's own API key. It
supports Anthropic, OpenAI, Google Gemini and OpenRouter. It needs no Mac, no server and no Claude sign-in.

- **One Rust runner, four providers.** Each provider has its own web search, which fact-checking and reference finding
  need. A shared Rust core hides the differences, so findings look the same as on the Mac.
- **Keys stay on the device.** A key is pasted once in Settings, kept in the iOS Keychain, and sent only to its
  provider.
- **A post costs the writer about $0.30 to $1.90** in model use, depending on provider and model. A Max plan's $100
  monthly API credit covers Anthropic use. Gemini's free tier covers copy-editing.
- **Two access paths are set aside.** A Claude sign-in or OAuth token in the app breaks Anthropic's terms. Reaching the
  Mac's service over Tailscale was judged too risky.
- **The gap in the market is real but narrow.** No file-based Markdown editor on iOS does fact-checking with sources and
  reference finding anchored to the text.
- **Build cost is about 9 to 15 weeks of work.** Running cost is about $99 a year, because users bring their own model
  access.
- **People would pay writing-app prices, not AI-tool prices.** A one-time unlock of about $25 fits the evidence. At 500
  to 2,000 buyers that is roughly $10,000 to $42,000 after Apple's cut.
- **The main new risk is App Review.** Apple has rejected at least one app for using an API key to unlock features. The
  design keeps the editor complete without a key to answer that.

This is not legal advice. Terms and prices below were fetched on 6 December 2026.

## Goals and product shape

The app lets a writer draft and revise a Markdown post on iPhone or iPad with the same assistant the Mac app has:
copy-edit, fact-check and find references.

Goals:

- Open and save `.md` files where they already live in iCloud Drive. No import step and no private library.
- Work well with dictation. System dictation and dictation keyboards go through the normal iOS text system.
- Keep the Mac app's rule: never interrupt the writer. No alerts, sheets or sign-in prompts while typing or dictating.
- Use the same prompts, findings model and Jev pre-filter as the Mac app, so the app behaves the same on every device.
- Stay inside each provider's terms. Every request uses a key the provider issued to the writer.

Not goals for the first version: a bibliography manager, collaboration, a private sync service, Android, or hosting
models for users.

How it looks on each device:

| | iPhone | iPad |
|---|---|---|
| Main use | Dictate a draft, review findings on the go | Full writing sessions, same as the Mac |
| Layout | Editor full screen. Findings in a sheet you pull up | Editor with the assistant pane beside it, resizable |
| Findings | Marks in the margin. Tap a mark to open its finding | Marks in the margin and a live list in the pane |
| Preview | Raw and Preview toggle | Raw and Preview toggle, or side by side |
| Keyboard | On-screen and dictation | Hardware keyboard shortcuts, ⌘E to check the paragraph |

Checks run in the background after a pause in typing, as continuous mode does on the Mac. The status line shows which
provider and model are in use. With no key set or no network, the app keeps working as a plain editor and the status
line says checks are paused.

## Files in iCloud Drive

The app edits files in place through the iOS document system, so iCloud Drive, On My iPhone and other file providers
such as Working Copy all work the same way.

- **Browser.** The app declares itself a document-based app that opens Markdown in place (`UISupportsDocumentBrowser`,
  `LSSupportsOpeningDocumentsInPlace`). The system document browser is the first screen.
- **Folders.** The writer can pick a folder once, such as `iCloud Drive/Blog`. The app keeps a security-scoped bookmark
  to it and shows it as a library, as iA Writer does.
- **Reading and writing.** All access goes through `UIDocument`, which coordinates with iCloud's sync daemon
  (`NSFileCoordinator`, `NSFilePresenter`). Autosave runs a few seconds after typing stops.
- **Files not yet downloaded.** The app asks iCloud to download the file and shows progress in the status line.
- **Edits from the Mac.** When the file changes on disk and the open copy has no unsaved edits, the app reloads it and
  keeps the cursor. Findings re-anchor to the new text or drop out, as they do on the Mac after an undo.
- **Conflicts.** When both devices edited offline, iCloud keeps both versions. The app keeps the current one open, marks
  the conflict in the status line, and offers a compare view when the writer taps it. It never asks mid-typing.

Findings do not sync in the first version. The Mac app keeps fact-check results in `~/Library/Application
Support/md-wingman/fact-checks/`, keyed by a hash of the text, and the iOS app keeps its own store the same way. If
findings should follow the document, a later version can write a sidecar file next to the post. That is a format
decision for both apps, so it is left open here.

## Model access: the writer's own API key

The app calls the model provider straight from the device, over HTTPS, with a key the writer pastes in. Nothing passes
through a server run by the project.

```text
 iPhone / iPad
┌───────────────────────────────┐        HTTPS, the writer's key
│ md-wingman for iOS            │ ─────▶ Anthropic
│  screen (gpui or Swift shell) │ ─────▶ OpenAI
│  wingman-core (Rust)          │ ─────▶ Google Gemini
│   findings · Jev · providers  │ ─────▶ OpenRouter
└───────────────────────────────┘
```

### The four providers

Copy-editing needs only text in and a structured reply out. Fact-checking and reference finding also need web search,
and each provider does that differently.

| Provider | Web search | Search price | Notes |
|---|---|---|---|
| [Anthropic](https://platform.claude.com/docs/en/about-claude/pricing) | Built-in web search and web fetch tools | $10 per 1,000 searches. Fetch is free beyond tokens | The models the Mac app's prompts were tuned on |
| [OpenAI](https://developers.openai.com/api/docs/pricing) | Built-in web search tool | $10 per 1,000 calls, plus the tokens of what it reads | |
| [Google Gemini](https://aistudio.google.com/docs/pricing) | Grounding with Google Search | 5,000 requests a month free on the paid tier, then $14 per 1,000 | The free tier has no search, so it covers copy-editing only |
| [OpenRouter](https://openrouter.ai/docs/features/web-search) | Its own web search tool, or the model's native search | $7 per 1,000 requests with the default engine, Exa. Native search at the provider's price | One key for many models. Structured replies work only on some models. Credit purchases carry a 5.5% fee |

### How the app hides the differences

- **One interface, four adapters.** `wingman-core` gets a provider interface with an adapter for each API. Each adapter
  turns a task into that provider's request and turns the streamed reply back into the events the Mac app already
  handles: `delta`, `status`, `done` and `error` (see [architecture.md](architecture.md)).
- **Same tasks and limits.** Copy-edit runs with no tools in one turn. Fact-check and find-references run with search
  only, with a cap on searches per run, as the service caps turns today.
- **Replies checked in the core.** Every provider is asked for the same reply schema, using its structured-output
  feature where it has one. The core validates the reply anyway and asks once for a repair if it fails. Whether Gemini
  allows search and a schema in one request needs checking in the spike.
- **Citations normalised.** Each provider returns sources in its own shape. The adapter maps them to the link list a
  finding already carries.
- **Model choice.** Each provider has a default model and a faster one for copy-editing. The writer can type any model
  id. For OpenRouter the app lists models from its API.

### Keys

- Keys are entered in Settings, never from a prompt while writing. Without a key the app is a complete editor, and the
  status line says no model is set.
- Each key is stored in the iOS Keychain, on this device only, and is not synced through iCloud.
- A key is sent only to its own provider. Keys and document text are never logged, by the same rules as the Mac app.
- Settings suggests setting a spending limit on the key at the provider.

### Claude plans and API credit

A Max plan includes [$100 of Claude API credit a month, and Ultra
$200](https://platform.claude.com/docs/en/about-claude/api-credits-for-subscribers). An Anthropic key from the linked
Console organisation draws on that credit, so the plan can pay for iOS use through a key that third-party apps are
allowed to use. The credit does not roll over and is not included in Pro.

### Results will differ by provider

The prompts were written for Claude. Before a provider is listed as supported, a fixed set of paragraphs with known
errors and checkable claims runs against it, and the app says which tasks each provider is good at. The Jev pre-filter
is separate from all four and works the same with any of them.

## Access paths set aside

### Claude sign-in on the device

An iOS app that signs in to Claude itself, or holds a Claude OAuth token, breaks Anthropic's published rules. This path
should not be built.

### What it would take

On the Mac, md-wingman never touches a credential. It runs Claude Code through the Agent SDK, and Claude Code does the
sign-in. iOS apps cannot start other programs, so Claude Code cannot run on an iPhone. The app would have to do one of
two things itself:

1. Run the Claude.ai OAuth flow in a web view and keep the resulting token, or
2. Accept a token from `claude setup-token` pasted in by the writer, and call Anthropic's servers with it.

### What Anthropic's terms say

| Source | Wording |
|---|---|
| [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), "Authentication and credential use" | "OAuth authentication is intended exclusively for purchasers of Claude Free, Pro, Max, Ultra, Team, and Enterprise subscription plans and is designed to support ordinary use of Claude Code and other native Anthropic applications." |
| Same section | "Anthropic does not permit third-party developers to offer Claude.ai login into their own applications, or to route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users. Moreover, developers may not collect, store, or intermediate Claude.ai credentials or session tokens — sign-in to a Claude account must complete through Anthropic's own flow." |
| Same section | "Nor does it prevent an end user from signing in to the unmodified Claude Code binary with their own Claude subscription" |
| Same section | "Anthropic reserves the right to take measures to enforce these restrictions and may do so without prior notice." |
| [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview) | "Unless previously approved, Anthropic does not allow third party developers to offer claude.ai login or rate limits for their products, including agents built on the Claude Agent SDK." |
| [Use the Claude Agent SDK with your Claude plan](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan) | Signed in with a plan, the Agent SDK and `claude -p` draw from the plan's limits. A change to that, announced for 15 June 2026, was paused. |

Both options above have the app storing a Claude.ai token, and option 1 also offers Claude.ai login. Each is named in
the second row. A private build for one person is still a third-party app holding a subscription token, and Anthropic
has enforced this before: press reports from January and February 2026 describe consumer tokens being blocked in
third-party clients ([The
Register](https://www.theregister.com/software/2026/02/20/anthropic-clarifies-ban-on-third-party-tool-access-to-claude/5014546)).
The risk is to the writer's Claude account, not only to the app.

### The Mac's service over Tailscale

The iOS app could instead reach `wingman-service` on the writer's Mac across a tailnet, and use whatever the Mac is
signed in with. The maintainer set this aside on 7 December 2026 as too risky. The reasons:

- Anthropic's legal page bars developers from routing requests "through Free, Pro, Max, or Ultra plan credentials on
  behalf of their users". A user's own Mac doing the routing may or may not fall under that, and the answer matters once
  the app is sold.
- It needs an always-on Mac, the Tailscale app, and a pairing step. iOS allows one VPN at a time.
- It needs new service code: a network listener, pairing, a launchd agent and result pickup after a dropped connection.

Nothing in the API-key design blocks adding it later for personal use.

## Architecture and build plan

Keep the logic in Rust and share it with the Mac app. The open choice is how much of the iOS screen is also Rust.

### A shared core

A new `crates/wingman-core`, with no UI toolkit in it, holds what both apps need. Most of it exists today inside
`crates/md-wingman` and moves out:

- findings and suggestions, and how they anchor to text and follow edits
- the continuous-mode debounce and the Jev pre-filter client (the app already calls TypeSafe directly from Rust)
- reflow, footnotes and other Markdown helpers
- the task prompts and reply schemas, moved out of `service/src/tasks.ts` into data files that the service and the core
  both read
- the new provider runner with its four adapters

The Mac app keeps its service and Claude Code. The service is TypeScript on the Agent SDK and cannot run on iOS, which
is why the runner is new Rust code. The contract fixtures check that the service and the runner produce the same shapes.
Later, the same runner could give the Mac app OpenAI and Gemini keys without Claude Code installed. That is not in this
plan.

### Options for the iOS screen

| Option | What is Rust | Text input and dictation | Risk |
|---|---|---|---|
| A. Rust core through UniFFI, thin Swift shell | All logic. Swift holds only the document browser, a `UITextView` editor and the layout | Native, so dictation, dictation keyboards, autocorrect and VoiceOver work as in any iOS app | Low. Costs a few thousand lines of Swift |
| B. gpui on iOS | Everything, reusing the Mac app's views | An experimental backend [merged into Zed on 14 October 2026](https://github.com/zed-industries/zed/pull/63068) bridges `UITextInput`. The Return key, hardware shortcuts and edit menus are not done | High. The pull request calls it "initial support, not full desktop or mobile feature parity". gpui-component is untested there |
| C. Tauri 2 or Dioxus | Logic in Rust, screen in a web view | WebKit's, which is good | Medium. A third UI stack, and the editor would not match the Mac app's |
| D. Slint or egui | Everything | Weak input-method support in surveys | High for a writing app |

Recommendation: spend the first week trying B on a real iPad, because reusing the Mac app's screens would roughly halve
the work. Dictation into the editor, selection handles and the document browser are the tests. If any fails, build A.
Option A keeps the project's Rust-only preference for everything that matters, with Swift limited to a shell.

### Phases

| Phase | Work | Estimate |
|---|---|---|
| 0. Spikes | gpui on an iPad, a UniFFI hello, one fact-check with search against each of the four providers from Rust | 1 week |
| 1. Shared core | Move logic out of the Mac app crate, prompts and schemas into data files, tests | 1 to 2 weeks |
| 2. Provider runner | Four adapters, streaming, search, reply validation, recorded fixtures, the evaluation set | 2 to 3 weeks |
| 3. iOS app, first version | Document browser, editor, marks, findings sheet and pane, Preview, key settings, TestFlight | 3 to 5 weeks |
| 4. Release | Accessibility, iPad keyboard, App Store listing and review, a demo mode for the reviewer | 2 to 4 weeks |

The total is 9 to 15 weeks of focused work. These are estimates, not measurements. Phase 2 can start with Anthropic and
OpenRouter, which between them reach every model, and add OpenAI and Gemini directly after.

## Competing apps

No app found here both edits plain Markdown files in iCloud Drive and checks facts and finds sources against the text.
Writing apps have the files and little AI. AI tools have the AI and not the files.

### Markdown writing apps on iPhone and iPad

| App | Price (US) | Where files live | AI today |
|---|---|---|---|
| [iA Writer](https://apps.apple.com/us/app/ia-writer/id775737172) | $19.99 once for iPhone and iPad. The Mac app is sold separately | Plain files in iCloud Drive, opened in place | No generation. Its Authorship feature marks which text is yours and which came from AI |
| [Ulysses](http://ulysses.app/pricing/) | $5.99 a month or $39.99 a year, all Apple devices | Its own iCloud library, plus external folders | A built-in rule-based proofreader. A button for Apple's system writing tools, per [9to5Mac](https://9to5mac.com/?p=1069852) |
| [Obsidian](https://obsidian.md/pricing) | Free. Sync is $4 to $5 a month | A folder of Markdown files, which can sit in iCloud Drive | Community plugins. Some run on iOS with your own Anthropic key. Plugins built on Claude Code are desktop-only |
| [Bear](https://bear.app/faq/features-and-price-of-bear-pro/) | Pro is $3.99 a month or $39.99 a year | Its own synced database, not files | None |
| [Drafts](https://apps.apple.com/us/app/drafts/id1236254471) | Free. Pro is $1.99 a month or $19.99 a year | Its own store. Actions export to files | Actions that call AI models with your own key |

### AI writing tools

| Tool | Price (US) | What it does | Works on your Markdown files |
|---|---|---|---|
| Grammarly | Pro about $12 a month billed yearly, $30 monthly | Grammar, style and rewrites, through a keyboard on iOS | No |
| Notion AI | Included in the Business plan, about $20 a member a month | General assistant inside Notion pages | No |
| Sudowrite | About $10 to $44 a month | Drafting help for fiction | No |
| Claude or ChatGPT apps | A chat plan the writer may already have | Anything, by pasting the draft into a chat | No. Results are not tied to places in the text |

Prices in the second table come from 2026 comparison articles, not vendor pages, so treat them as approximate. The first
table's prices come from each vendor's site or App Store listing on 6 December 2026. Where files live, and the Bear and
iA Writer AI notes, are from general knowledge of those apps and were not re-checked.

### Where md-wingman would sit

- **Closest substitute:** pasting a draft into the Claude app. It is free with a plan the writer already has. It loses
  on anchoring: findings there are a chat reply, not marks beside the sentence.
- **Closest product:** Obsidian with a Claude plugin. It is free and flexible, aimed at notes and vaults, and built by
  many hands. A focused writing tool with a copy desk beats it on finish, not on features.
- **Stance:** iA Writer's Authorship shows its users care about keeping their own words. md-wingman shares that stance
  and goes one step further. It checks the writing and never writes it.
- **What others could copy:** a fact-check pane is not hard to add. The lasting difference is the workflow, with
  background checks, the Jev pre-filter, findings that live and die with the text, and the same behaviour on Mac and
  iOS.

## Costs

Building it costs time, about 9 to 15 weeks. Running it costs the developer about $99 a year, because each user pays for
their own model use.

### Fixed costs

| Item | Cost | Note |
|---|---|---|
| Apple Developer Program | $99 a year | From memory, since Apple's membership page did not show the price when fetched. The same membership gives the Mac app its Developer ID and notarization |
| Apple's commission | 15% of sales | [Small Business Program](https://developer.apple.com/app-store/small-business-program/) rate, for developers under $1 million a year in proceeds |
| Servers | $0 | There is no backend. The app talks to the model provider directly |
| Test keys | A few dollars a month | For the evaluation set across four providers |

### What a user pays for model use

The cost depends on how much checking a post gets and on the model. This is an estimate for one 1,500-word post.
md-wingman's real token use has not been measured, so the workload is an assumption.

| | Input tokens | Output tokens | Web searches |
|---|---|---|---|
| 15 paragraph copy-edits | 22,500 | 6,000 | 0 |
| 3 fact-check runs | 180,000 | 6,000 | 15 |
| 2 reference searches | 120,000 | 4,000 | 10 |
| 1 whole-document review | 4,000 | 1,500 | 0 |
| **One post** | **326,500** | **17,500** | **25** |

At each provider's list prices on 6 December 2026, with no prompt caching. The same token counts are used for every
model, though tokenizers differ.

| Provider and model | Per million tokens, in and out | Search for one post | One post | 8 posts a month | 30 posts a month |
|---|---|---|---|---|---|
| Anthropic Claude Haiku 5.5 | $0.10 and $0.50 | $0.25 | $0.29 | $2.30 | $8.80 |
| Anthropic Claude Sonnet 5.5 | $2 and $10 | $0.25 | $1.08 | $8.60 | $32 |
| Anthropic Claude Opus 5.5 | $4 and $20 | $0.25 | $1.91 | $15 | $57 |
| OpenAI gpt-6-luna | $0.10 and $0.50 | $0.25 | $0.29 | $2.30 | $8.80 |
| OpenAI gpt-6.1-terra | $1 and $5 | $0.25 | $0.66 | $5.30 | $20 |
| OpenAI gpt-6.2-sol | $2 and $10 | $0.25 | $1.08 | $8.60 | $32 |
| Gemini 3.8 Flash | $0.75 and $3.75 | $0, inside the free allowance | $0.31 | $2.50 | $9.30 |
| Gemini 3.1 Pro Preview | $2 and $12 | $0, inside the free allowance | $0.86 | $6.90 | $26 |

Gemini 3.8 Flash doubles in price on 1 January 2027, which takes a post to about $0.62. Through OpenRouter a post costs
the model's price there, plus about $0.18 for 25 searches with Exa, plus the 5.5% fee on credit purchases.

Fact-checking dominates, because search results are long. The Jev pre-filter lowers all of these by skipping paragraphs
that do not need a check. A Max subscriber's $100 monthly API credit covers even daily posting on Opus.

### If the developer paid for the models instead

A version where users need no key means holding an Anthropic API key on a server, metering each user, and charging a
subscription. That is allowed under the commercial terms. It adds a backend, accounts, abuse controls and a bill that
grows with use. At $1 to $2 a post, a $9.99 monthly plan leaves little after Apple's 15% for anyone who writes weekly.
It is not in this plan.

## Willingness to pay and pricing

Some people would pay, at writing-app prices of about $20 to $40, and the group is small. This rests on price
comparisons and reasoning. There is no survey or sales data behind it.

### Who would buy

| Group | Why they would pay | Size |
|---|---|---|
| md-wingman Mac users | The same assistant away from the desk | As large as the Mac app's user base, which is just starting |
| Technical writers and bloggers who already hold an API key | Fact-checking and references on their own files, with a model they choose. Four providers means most key holders are covered | Small. They must be comfortable pasting a key |
| iA Writer and Ulysses users who want checking without a ghostwriter | A copy desk that leaves the words theirs | The largest group, and the hardest to reach. Most have never created an API key |

### What limits the price

- Users already pay for the model. An app that brings no model cannot charge the $10 to $30 a month that AI tools
  charge.
- The comparison set charges $19.99 once (iA Writer) or $20 to $40 a year (Drafts, Bear, Ulysses).
- The Mac app is free and open source under Apache 2.0. A paid iOS build is normal for open-source apps, since the App
  Store build is a convenience. A high price would still sit oddly beside a free Mac app.
- Setup is real work: the writer must create an API key and paste it in. That step loses buyers. Gemini's free tier
  softens it for copy-editing.

### Pricing options

| Option | Price | For | Against |
|---|---|---|---|
| Free | $0 | Widest reach. Helps the Mac app. No support duty to paying customers | Does not cover the $99 a year or the time |
| One-time unlock (recommended) | Editor free. Assistant unlocked for $24.99, iPhone and iPad together | Matches iA Writer's model. Fits an app with no running cost. No subscription fatigue | Income arrives once per buyer |
| Small subscription | $2.99 a month or $24.99 a year | Steady income for upkeep | Hard to justify with no service behind it |
| Hosted plan later | $9.99 a month, no key needed | Reaches the largest group | Needs the backend described under Costs, and thin margins |

With the one-time unlock, each sale brings in about $21 after Apple's 15%. That is about $10,600 at 500 buyers and
$42,500 at 2,000. Against 9 to 15 weeks of work, it pays as a product only near the top of that range. It pays more
reliably as the thing that makes the Mac app a complete setup.

A cheap test comes before any of this: a waitlist on md-wingman.dev that asks which provider people would use and what
they would pay, and a TestFlight build for the first hundred.

## Risks and open questions

| Risk | What happens | Response |
|---|---|---|
| App Review rejects an app that needs the user's API key | Apple rejected one such app in 2024 under guideline 3.1.1, saying the key unlocked features outside In-App Purchase ([developer forum thread](https://developer.apple.com/forums/thread/763884)). Other key-based apps are on the store | Keep the editor complete without a key. Sell the assistant unlock through In-App Purchase. Present the key as connecting the writer's own provider account. Ship a demo mode so the reviewer needs no key |
| Results differ between providers | A weak model gives poor fact-checks and the app takes the blame | The evaluation set, a supported list per task, and sensible default models |
| Four APIs to keep up with | A provider changes its search tool or reply format | Thin adapters, recorded fixtures in CI, and OpenRouter as a route to any model if a direct adapter breaks |
| A key leaks from the device | Someone else spends the writer's money | Keychain storage on the device only, no logging, and the spending-limit advice in Settings |
| gpui on iOS is not ready | The spike fails | Build the Swift shell over the Rust core. One week lost |
| Document text goes to the chosen provider | Privacy concern | The status line names the provider. Text goes only there, never through a server run by the project |

Open questions for the maintainer:

- Is this a personal tool first, with a public release later, or a product from the start? The first can skip the
  release phase.
- Which provider is built first?
- Should findings follow the document between devices in a sidecar file, or stay per device?
- Should the Mac app get the same four-provider runner later, so it works without Claude Code?

## Sources

All pages were opened on 6 December 2026.

- Anthropic: [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [Agent SDK
  overview](https://code.claude.com/docs/en/agent-sdk/overview), [Use the Claude Agent SDK with your Claude
  plan](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan), [API credits
  for Max, Ultra, and Team plans](https://platform.claude.com/docs/en/about-claude/api-credits-for-subscribers), [Claude
  API pricing](https://platform.claude.com/docs/en/about-claude/pricing)
- Other providers: [OpenAI API pricing](https://developers.openai.com/api/docs/pricing), [Gemini API
  pricing](https://aistudio.google.com/docs/pricing), [OpenRouter web
  search](https://openrouter.ai/docs/features/web-search), [OpenRouter structured
  outputs](https://openrouter.ai/docs/features/structured-outputs), [OpenRouter platform
  fee](https://openrouter.ai/blog/announcements/simplifying-our-platform-fee/)
- Enforcement history: [The Register, 20 February
  2026](https://www.theregister.com/software/2026/02/20/anthropic-clarifies-ban-on-third-party-tool-access-to-claude/5014546)
- gpui on iOS: [zed-industries/zed pull request 63068](https://github.com/zed-industries/zed/pull/63068)
- Apple: [App Store Small Business Program](https://developer.apple.com/app-store/small-business-program/), [developer
  forum thread on guideline 3.1.1 and API keys](https://developer.apple.com/forums/thread/763884)
- Competitors: [iA Writer on the App Store](https://apps.apple.com/us/app/ia-writer/id775737172), [Ulysses
  pricing](http://ulysses.app/pricing/), [Obsidian pricing](https://obsidian.md/pricing), [Bear
  Pro](https://bear.app/faq/features-and-price-of-bear-pro/), [Drafts on the App
  Store](https://apps.apple.com/us/app/drafts/id1236254471), [9to5Mac on Ulysses](https://9to5mac.com/?p=1069852),
  [Obsidian plugin: Vault Companion for Claude](https://community.obsidian.md/plugins/vault-companion-for-claude)
