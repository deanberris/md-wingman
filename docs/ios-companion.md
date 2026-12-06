# Design: md-wingman for iPhone and iPad

Status: proposal, 6 December 2026. Nothing here is built. Prices and terms were checked on that date.

## Summary

Build the iPhone and iPad app as a companion that talks to the md-wingman service on the writer's own Mac over
Tailscale, and add an API-key mode for when the Mac is off. Do not put a Claude sign-in or OAuth token in the iOS app.

- **Claude sign-in on the device is not allowed.** Anthropic's Claude Code legal page says third-party developers may
  not offer Claude.ai login in their own apps, and may not collect or store Claude.ai session tokens. iOS also cannot
  run Claude Code, so the app would have to hold the token itself. That is exactly the prohibited case.
- **The Tailscale path keeps today's arrangement.** Claude Code stays on the Mac, unmodified, signed in by its owner.
  The phone sends text to that person's own service and gets findings back. No credential leaves the Mac. This reads as
  allowed for personal use. Ask Anthropic before selling it as "use your Claude plan on iPhone".
- **The compliant on-device path is an API key.** A Max plan now includes $100 of Claude API credit a month, which
  covers a writer's use many times over. A typical post costs about $1 on Claude Sonnet 5.5 by the estimate below.
- **The gap in the market is real but narrow.** No file-based Markdown editor on iOS does fact-checking with sources and
  reference finding anchored to the text. The AI writing tools that come close do not work on your files.
- **Build cost is about 10 to 16 weeks of work.** Running cost is about $99 a year, because users bring their own model
  access.
- **People would pay writing-app prices, not AI-tool prices.** A one-time unlock of about $25 fits the evidence. At 500
  to 2,000 buyers that is roughly $10,000 to $42,000 after Apple's cut. It is a good companion to the Mac app and a weak
  stand-alone business.

This is not legal advice. The terms reading below quotes Anthropic's pages as fetched on 6 December 2026.

## Goals and product shape

The app lets a writer draft and revise a Markdown post on iPhone or iPad with the same assistant the Mac app has:
copy-edit, fact-check and find references.

Goals:

- Open and save `.md` files where they already live in iCloud Drive. No import step and no private library.
- Work well with dictation. System dictation and dictation keyboards go through the normal iOS text system.
- Keep the Mac app's rule: never interrupt the writer. No alerts, sheets or sign-in prompts while typing or dictating.
- Use the same prompts, findings model and Jev pre-filter as the Mac app, so results match across devices.
- Stay inside Anthropic's terms without relying on a loophole.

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
model access is in use and whether the Mac is reachable. When the Mac is unreachable the app keeps working as a plain
editor and queues nothing silently: the status line says checks are paused.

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

## Path 1: Claude sign-in on the device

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

### Compliant ways to get the same result

| Option | How it works | Who pays |
|---|---|---|
| API key on the device | The writer pastes an Anthropic API key once. It is kept in the iOS Keychain. The app calls the Messages API directly with the web search tool | The writer's Claude Console account. Max plans include [$100 of API credit a month, Ultra $200](https://platform.claude.com/docs/en/about-claude/api-credits-for-subscribers) |
| Another provider | The same provider mode the Mac app has: OpenRouter, or Ollama or LM Studio on the Mac reached over Tailscale | The provider, or nothing for a local model |
| The Mac's service over Tailscale | Path 2 below. Claude Code stays on the Mac | The Claude plan's limits |
| Approval from Anthropic | The Agent SDK note allows exceptions "previously approved". The legal page points to [contact sales](https://www.anthropic.com/contact-sales) for questions | Depends on the answer |

The monthly API credit matters most here. It gives a Max subscriber the thing this path was after, model use already
paid for by the plan, through a key that third-party apps are allowed to use. The credit does not roll over and is not
available on Pro.

## Path 2: the Mac's service over Tailscale

The iOS app connects to `wingman-service` on the writer's Mac across their tailnet and speaks the protocol the Mac app
already uses (see [architecture.md](architecture.md)). This is the path to build first.

```text
 iPhone / iPad                        the tailnet                     the Mac
┌──────────────────────┐   WebSocket over HTTPS    ┌──────────────────────────────────┐
│ md-wingman for iOS   │ ────────────────────────▶ │ tailscale serve (HTTPS, tailnet) │
│ editor, findings     │ ◀──────────────────────── │   └▶ wingman-service on 127.0.0.1│
│ Rust core + transport│   NDJSON events           │        └▶ Claude Code (`claude`) │
└──────────────────────┘                           └──────────────────────────────────┘
```

### Why it fits

- The service takes text in the request and returns findings. It reads no files, so it does not care where the document
  lives.
- Whatever the Mac is set up with keeps working: a Claude plan, an API key, or another provider. The `hello` reply
  already reports which.
- No credential is on the phone. The phone holds only a pairing token for the writer's own service.

### What has to change on the Mac

Today the service listens on a Unix socket with mode 0600 and exits when the Mac app closes its stdin. A phone cannot
reach that. The changes:

1. **A remote listener.** A `--listen 127.0.0.1:<port>` mode that carries the same one-JSON-object-per-line messages
   over a WebSocket. `tailscale serve` puts it on `https://<mac>.<tailnet>.ts.net`, reachable only inside the tailnet,
   with a certificate Tailscale manages. The service never binds a public address.
2. **Pairing.** The Mac app shows a QR code holding the tailnet address and a random token. The iOS app scans it and
   keeps the token in its Keychain. The service refuses any connection without it. Tailscale Serve also passes the
   caller's tailnet identity in a header, which the service checks against an allow-list.
3. **A life of its own.** A launchd agent runs the service when the Mac app is closed. The Mac must be awake, so the
   setup screen says to turn on "Wake for network access" or keep the Mac from sleeping.
4. **Tasks that survive a dropped connection.** iOS suspends apps in the background, and a fact-check can run for a
   minute. The service keeps a finished result for a few minutes so the app can collect it on reconnect, by task id.
5. **Protocol version 2.** The `hello` gains the token and a device name. Everything else stays, so the Mac app and the
   contract fixtures change little.

### Limits to design around

- The writer installs the Tailscale app and connects it. iOS allows one VPN at a time, so a work or privacy VPN turns
  Tailscale off.
- Tailscale's [Personal plan](https://tailscale.com/pricing) is free for up to 6 users with unlimited devices, and is
  marked for non-commercial use. Each user brings their own tailnet, so that limit applies to them, not to the app.
- Embedding Tailscale in the app, so the Tailscale app is not needed, may be possible with Tailscale's embedding
  libraries. That was not verified for iOS, so it is not in the plan.
- Tailscale is a convenience, not a requirement. Any private route to the Mac works, since the app only needs an HTTPS
  address and the token.

### Terms reading

This keeps the case Anthropic's legal page explicitly leaves open: "an end user ... signing in to the unmodified Claude
Code binary with their own Claude subscription". The writer runs it on their own Mac, for themselves, at an individual's
volume. That reads as within the rules for personal use.

Selling an app whose headline is "use your Claude plan from your iPhone" is less clear. The same page bars developers
from routing requests "through Free, Pro, Max, or Ultra plan credentials on behalf of their users". The user runs the
service, not the developer, but Anthropic may not draw the line there. Ask them before a public release leans on this
path, and make API-key mode the default in the App Store build until they answer.

## Architecture and build plan

Keep the logic in Rust and share it with the Mac app. The open choice is how much of the iOS screen is also Rust.

### A shared core

A new `crates/wingman-core`, with no UI toolkit in it, holds what both apps need. Most of it exists today inside
`crates/md-wingman` and moves out:

- findings and suggestions, and how they anchor to text and follow edits
- the continuous-mode debounce and the Jev pre-filter client (the app already calls TypeSafe directly from Rust)
- reflow, footnotes and other Markdown helpers
- `wingman-client`, with the transport made swappable: the Unix socket on the Mac, a WebSocket for a remote service
- a new direct runner that calls the Claude Messages API with an API key, for use without the Mac

The direct runner is needed because the service is TypeScript on the Agent SDK and cannot run on iOS. It uses the same
prompts and reply schemas as `service/src/tasks.ts`. Those move to data files that both the service and the core read,
and the contract fixtures check both.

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
| 0. Spikes | gpui on an iPad, a UniFFI hello, the service reached through `tailscale serve` | 1 week |
| 1. Remote service | Listener, pairing, launchd agent, result pickup, protocol 2, Mac setup screen | 1 to 2 weeks |
| 2. Shared core | Move logic out of the Mac app crate, swappable transport, tests | 1 to 2 weeks |
| 3. iOS app, first version | Document browser, editor, marks, findings sheet and pane, Preview, the Tailscale path, TestFlight | 3 to 5 weeks |
| 4. On-device access | Direct runner with an API key, provider mode, Keychain, Jev key | 2 weeks |
| 5. Release | Accessibility, iPad keyboard, App Store listing and review, a demo mode for the reviewer | 2 to 4 weeks |

The total is 10 to 16 weeks of focused work. These are estimates, not measurements. Phases 1 and 2 also improve the Mac
app, and phase 1 alone lets a second Mac use the first one's service.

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

Building it costs time, about 10 to 16 weeks. Running it costs the developer about $99 a year, because each user pays
for their own model use.

### Fixed costs

| Item | Cost | Note |
|---|---|---|
| Apple Developer Program | $99 a year | From memory, since Apple's membership page did not show the price when fetched. The same membership gives the Mac app its Developer ID and notarization |
| Apple's commission | 15% of sales | [Small Business Program](https://developer.apple.com/app-store/small-business-program/) rate, for developers under $1 million a year in proceeds |
| Tailscale | $0 | Each user's own Personal plan |
| Servers | $0 | There is no backend. The app talks to the user's Mac or to the model provider |

### What a user pays for model use

Over Tailscale with a Claude plan, use counts against the plan's limits and costs nothing extra. With an API key, the
cost depends on how much checking a post gets. This is an estimate for one 1,500-word post. md-wingman's real token use
has not been measured, so the workload is an assumption.

| | Input tokens | Output tokens | Web searches |
|---|---|---|---|
| 15 paragraph copy-edits | 22,500 | 6,000 | 0 |
| 3 fact-check runs | 180,000 | 6,000 | 15 |
| 2 reference searches | 120,000 | 4,000 | 10 |
| 1 whole-document review | 4,000 | 1,500 | 0 |
| **One post** | **326,500** | **17,500** | **25** |

At [Claude API prices](https://platform.claude.com/docs/en/about-claude/pricing) on 6 December 2026, with web search at
$10 per 1,000 searches and no prompt caching:

| Model | Price per million tokens, in and out | One post | 8 posts a month | 30 posts a month |
|---|---|---|---|---|
| Claude Haiku 5.5 | $0.10 and $0.50 | $0.29 | $2.30 | $8.80 |
| Claude Sonnet 5.5 | $2 and $10 | $1.08 | $8.60 | $32 |
| Claude Opus 5.5 | $4 and $20 | $1.91 | $15 | $57 |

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
| md-wingman Mac users with a Claude plan | The same assistant on the couch or the train, at no extra model cost | As large as the Mac app's user base, which is just starting |
| Technical writers and bloggers with an API key or a Max plan's credit | Fact-checking and references on their own files, with a model they choose | Small. They must be comfortable pasting a key |
| iA Writer and Ulysses users who want checking without a ghostwriter | A copy desk that leaves the words theirs | The largest group, and the hardest to reach. Most will not set up a key or a tailnet |

### What limits the price

- Users already pay for the model. An app that brings no model cannot charge the $10 to $30 a month that AI tools
  charge.
- The comparison set charges $19.99 once (iA Writer) or $20 to $40 a year (Drafts, Bear, Ulysses).
- The Mac app is free and open source under Apache 2.0. A paid iOS build is normal for open-source apps, since the App
  Store build is a convenience. A high price would still sit oddly beside a free Mac app.
- Setup is real work: a tailnet and an always-on Mac, or an API key. Each step loses buyers.

### Pricing options

| Option | Price | For | Against |
|---|---|---|---|
| Free | $0 | Widest reach. Helps the Mac app. No support duty to paying customers | Does not cover the $99 a year or the time |
| One-time unlock (recommended) | Editor free. Assistant unlocked for $24.99, iPhone and iPad together | Matches iA Writer's model. Fits an app with no running cost. No subscription fatigue | Income arrives once per buyer |
| Small subscription | $2.99 a month or $24.99 a year | Steady income for upkeep | Hard to justify with no service behind it |
| Hosted plan later | $9.99 a month, no key needed | Reaches the largest group | Needs the backend described under Costs, and thin margins |

With the one-time unlock, each sale brings in about $21 after Apple's 15%. That is about $10,600 at 500 buyers and
$42,500 at 2,000. Against 10 to 16 weeks of work, it pays as a product only near the top of that range. It pays more
reliably as the thing that makes the Mac app a complete setup.

A cheap test comes before any of this: a waitlist on md-wingman.dev that asks which access path people would use and
what they would pay, and a TestFlight build for the first hundred.

## Risks and open questions

| Risk | What happens | Response |
|---|---|---|
| Anthropic reads the Tailscale path as routing plan credentials | The App Store build could not offer it | Ask Anthropic before release. Default the public build to API-key mode. Keep the Tailscale path for source builds and personal use |
| Anthropic changes how the Agent SDK draws on plans | A change was announced for June 2026 and then paused. It could return | The service already supports API keys and other providers, so the app keeps working |
| gpui on iOS is not ready | The spike fails | Build the Swift shell over the Rust core. One week lost |
| App Review cannot test an app that needs a Mac and a tailnet | Rejection | Ship a demo mode built on the existing `WINGMAN_FAKE` runner, and give the reviewer API-key steps |
| The Mac is asleep or Tailscale is off | Checks stop | The status line says so. API-key mode is the fallback. Nothing interrupts the writer |
| Document text crosses the network | Privacy concern | Over Tailscale it goes only to the user's Mac. In API-key mode it goes to the provider, as on the Mac. No text is logged, by the existing logging rules |

Open questions for the maintainer:

- Is this a personal tool first, with a public release later, or a product from the start? The first needs only phases 0
  to 3.
- Should findings follow the document between devices in a sidecar file, or stay per device?
- Should Anthropic be asked about the Tailscale path now, or only before a public release?

## Sources

All pages were opened on 6 December 2026.

- Anthropic: [Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [Agent SDK
  overview](https://code.claude.com/docs/en/agent-sdk/overview), [Use the Claude Agent SDK with your Claude
  plan](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan), [API credits
  for Max, Ultra, and Team plans](https://platform.claude.com/docs/en/about-claude/api-credits-for-subscribers), [Claude
  API pricing](https://platform.claude.com/docs/en/about-claude/pricing)
- Enforcement history: [The Register, 20 February
  2026](https://www.theregister.com/software/2026/02/20/anthropic-clarifies-ban-on-third-party-tool-access-to-claude/5014546)
- Tailscale: [pricing](https://tailscale.com/pricing)
- gpui on iOS: [zed-industries/zed pull request 63068](https://github.com/zed-industries/zed/pull/63068)
- Apple: [App Store Small Business Program](https://developer.apple.com/app-store/small-business-program/)
- Competitors: [iA Writer on the App Store](https://apps.apple.com/us/app/ia-writer/id775737172), [Ulysses
  pricing](http://ulysses.app/pricing/), [Obsidian pricing](https://obsidian.md/pricing), [Bear
  Pro](https://bear.app/faq/features-and-price-of-bear-pro/), [Drafts on the App
  Store](https://apps.apple.com/us/app/drafts/id1236254471), [9to5Mac on Ulysses](https://9to5mac.com/?p=1069852),
  [Obsidian plugin: Vault Companion for Claude](https://community.obsidian.md/plugins/vault-companion-for-claude)
