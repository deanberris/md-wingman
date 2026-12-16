# md-wingman

A native macOS Markdown editor with Claude always on hand in a sidebar, to
fact-check what you write, find references for it, and suggest copy edits.

Website: [md-wingman.dev](https://md-wingman.dev/) ·
Sponsor: [github.com/sponsors/deanberris](https://github.com/sponsors/deanberris)

> **Status: early development.** The editor and all three assistant features
> work, but the app has seen little use on macOS yet, so expect rough edges.

## What it is meant to be

md-wingman is a writing tool first. You write Markdown in a calm, minimal
editor, and an assistant sits beside the text, ready when you want a second
opinion and out of the way when you don't.

Assistant features, in priority order:

- **Copy-editing.** Select a sentence or paragraph and get suggested edits
  inline, which you accept or reject one at a time.
- **Fact-checking.** Flag claims in the selection that look doubtful, with an
  explanation and sources in the sidebar.
- **Reference lookup.** Search the web for sources that support or challenge a
  claim, and insert the one you pick as a Markdown link or footnote.

Bibliography management may come later, but it is out of scope for the first
version.

## Design

- **Native macOS app written in Rust**, with [gpui](https://gpui.rs) and
  gpui-component. The [toolkit choice](docs/toolkit-choice.md) explains why.
- **Minimal, TUI-inspired look** with careful typography.
- **Raw and preview modes.** A toggle switches between the raw Markdown and a
  rendered preview.

## Architecture

```text
┌────────────────────────┐   requests (Unix socket)   ┌────────────────────────┐
│ md-wingman (Rust GUI)  │ ─────────────────────────▶ │ assistant service      │
│ editor, preview,       │                            │ Claude Agent SDK       │
│ assistant sidebar      │ ◀───────────────────────── │ TypeScript, Bun binary │
└────────────────────────┘      streamed replies      └────────────────────────┘
   starts / stops service                                  calls Claude
```

- The **Rust app** is the editor and the sidebar. It starts and stops the
  assistant service and talks to it over a local Unix socket.
- The **assistant service** is a small local background process built on the
  Claude Agent SDK. It makes all the model calls, using your own Claude
  subscription login by default, or an API key if you choose. It is written in
  TypeScript and compiled to a single executable with Bun, so it can ship
  inside the app bundle.

More detail is in [docs/architecture.md](docs/architecture.md).

## Run it on a Mac

You need:

- [Rust](https://rustup.rs), installed with rustup. The repository pins the Rust version it needs (1.100), and rustup
  downloads it on the first build. If you already have Rust, run `rustup update` first so rustup itself is current.
- [Bun](https://bun.sh): `curl -fsSL https://bun.sh/install | bash`
- [Claude Code](https://claude.com/claude-code), signed in. Run `claude` once and log in with your Claude account.
- Xcode command-line tools: `xcode-select --install`. If the build stops with an error about `metal`, install the full
  Xcode from the App Store, then run `sudo xcode-select -s /Applications/Xcode.app`.

Then:

```sh
git clone https://github.com/deanberris/md-wingman && cd md-wingman
scripts/dev.sh                  # an empty document
scripts/dev.sh notes/draft.md   # or open a file
```

The first time it opens, md-wingman shows a short setup in the Assistant pane. It checks that Claude Code is installed
and signed in (`claude auth status`), and if not, gives you the command to install it or to sign in (`claude auth
login`), or lets you use [another model](#other-models-openrouter-ollama-lm-studio) instead. Copy a command into
Terminal yourself, or press **Run in Terminal** and md-wingman opens a Terminal window running it. It checks again every
few seconds, so it notices once you've signed in. The second step, setting up the Jev pre-filter, is optional and can be
skipped. Setup never takes the focus from the editor, so you can start writing straight away. It comes back at the next
launch until Claude Code is signed in, and you can reopen it any time from Assistant ▸ Setup….

The first build takes a few minutes. md-wingman uses your Claude subscription by default and ignores any
`ANTHROPIC_API_KEY` in your environment. To use [an API key](#api-keys-anthropic-openai-gemini) instead, set one in
Assistant ▸ Model Provider…. The status bar shows which one is in use.

### API keys: Anthropic, OpenAI, Gemini

Instead of your Claude plan, md-wingman can run on an API key of your own. Open **Assistant ▸ Model Provider…** (or
**Use another model provider…** in setup), pick **Anthropic**, **OpenAI** or **Gemini**, paste the key, and press
**Save and use**:

| | key from | model, for example | web search |
|---|---|---|---|
| Anthropic | [platform.claude.com/settings/keys](https://platform.claude.com/settings/keys) | optional; empty uses Claude Code's default | Anthropic's, as with the plan |
| OpenAI | [platform.openai.com/api-keys](https://platform.openai.com/api-keys) | `gpt-6.2-astra` | OpenAI's own |
| Gemini | [aistudio.google.com/apikey](https://aistudio.google.com/apikey) | `gemini-4-hydrogen` (Gemini 3 or later) | Google Search |

- With an **Anthropic** key, Claude Code still runs the tasks, billed to your API account. It has to be installed, but
  not signed in.
- With an **OpenAI** or **Gemini** key, md-wingman calls the provider's API itself. Claude Code isn't started, and
  doesn't have to be installed, so nothing about your Claude sign-in can reach them. The passage, and the context
  around it, go to the provider you chose; md-wingman asks the provider not to store the request.
- Each key has its own entry in [md-wingman's own keychain](#where-your-keys-are-kept), so switching providers doesn't
  lose one. **Remove key** deletes the one for the provider shown.
- Fact-checks and references search the web with the provider's own search, which the provider bills for. Turn **Web
  search** off to have them work from what the model knows.
- Replies from OpenAI and Gemini arrive in one piece when the task is done, not word by word.

In the environment, which wins over the settings: `WINGMAN_AUTH=api_key ANTHROPIC_API_KEY=… scripts/dev.sh`, or
`WINGMAN_AUTH=provider WINGMAN_PROVIDER_API=openai WINGMAN_PROVIDER_TOKEN=… WINGMAN_MODEL=gpt-6.2-astra scripts/dev.sh`
(`gemini` likewise).

### Other models: OpenRouter, Ollama, LM Studio

md-wingman can also use a model that isn't Claude, through any service that speaks Anthropic's Messages API. Claude Code
still runs the tasks; it just sends its requests there instead. Open **Assistant ▸ Model Provider…** (or **Use another
model provider…** in setup), pick a preset or fill in your own, and press **Save and use**:

| | base URL | token | model, for example |
|---|---|---|---|
| [OpenRouter](https://openrouter.ai/docs/guides/guides/claude-code-integration) | `https://openrouter.ai/api` | an OpenRouter API key | `moonshotai/kimi-k2` |
| [Ollama](https://docs.ollama.com/api/anthropic-compatibility) 0.14 or later, on this Mac | `http://localhost:11434` | none | `qwen3:14b` (pull it first) |
| LM Studio's local server | `http://localhost:1234` | none | the loaded model's identifier |

- The token is kept in [md-wingman's own keychain](#where-your-keys-are-kept), not in the settings file. Your Claude
  sign-in is never sent to the provider: md-wingman always gives Claude Code the provider's token, or a placeholder when
  there is none, so it can't fall back to your Claude login.
- **Fast model** is what Claude Code uses for its quick background calls, such as reading a fetched page. Leave it empty
  to use the main model.
- **Web search** is off by default, because most providers don't run Anthropic's server-side search tool. Without it,
  fact-checks and references work from what the model knows and from pages it fetches, and say so. Turn it on only if
  your provider supports it.
- How good the suggestions are depends on the model. Small local models often struggle with the structured replies
  md-wingman asks for.
- Saving restarts the assistant on the new provider; anything it was working on is cancelled. **Use Claude instead**
  switches back and keeps the provider's settings for next time.
- Claude Code still has to be installed, but it doesn't need to be signed in.

Without the app's settings, the same can be set in the environment, which wins over the settings:

```sh
WINGMAN_AUTH=provider WINGMAN_PROVIDER_URL=http://localhost:11434 WINGMAN_MODEL=qwen3:14b scripts/dev.sh
```

Add `WINGMAN_PROVIDER_TOKEN`, `WINGMAN_PROVIDER_NAME`, `WINGMAN_FAST_MODEL` and `WINGMAN_WEB_SEARCH=1` as needed.

### Install it as an app

`scripts/dev.sh` runs the app from the terminal. To get md-wingman.app in your Applications folder, which you can open
from Finder, Spotlight or the Dock, run:

```sh
scripts/install.sh
```

It builds the app and the assistant service, packages them as `md-wingman.app`, signs it and copies it to
`/Applications` (or `~/Applications` if `/Applications` isn't writable; set `WINGMAN_INSTALL_DIR` to choose). Run it
again after `git pull` to update; the app tells you in its status bar when there's a new version.

It signs with your Apple Development certificate when you have one (signing in to Xcode with your Apple ID under
Settings ▸ Accounts creates one; a free account is enough), and ad-hoc otherwise. Either way, macOS opens it without
complaint: an app you build yourself isn't quarantined, so Gatekeeper doesn't ask for a Developer ID signature.

### Have a coding agent build and install it

You don't need to download a build that someone else made. A coding agent such as [Claude
Code](https://claude.com/claude-code) can build md-wingman from source on your own Mac. Clone the repository, start the
agent in it, and ask:

> Build and install md-wingman on this Mac by following AGENTS.md.

[AGENTS.md](AGENTS.md) tells the agent what to check, what to install (asking you first), how to build, sign and install
the app, and which steps it must leave to you, such as signing in to Claude. Claude Code reads it through
[CLAUDE.md](CLAUDE.md). A first-run setup assistant inside the app, to walk you through signing in and the optional
TypeSafe key, is in the works.

### Download a build (unsigned, for early adopters)

Releases on the [Releases page](../../releases) come with a ready-made `md-wingman.app` for Apple Silicon Macs, built by
GitHub Actions from a version tag. You still need [Claude Code](https://claude.com/claude-code) installed and signed in.

These builds are **unsigned**: signed ad-hoc rather than with an Apple Developer ID, and not notarized, because
Developer ID needs the paid Apple Developer Program. They are for early adopters who are happy to approve the app by
hand. In practice:

- **macOS stops it the first time you open it.** Choose Done, then open System Settings ▸ Privacy & Security, find the
  message about md-wingman and choose **Open Anyway**. Or, for a download you have verified, run `xattr -d
  com.apple.quarantine /Applications/md-wingman.app`. You do this again after each update.
- **There is no publisher identity**, so verify what you downloaded instead. Every release file has a GitHub artifact
  attestation, which proves it was built by this repository's release workflow from the tagged source, and
  `SHA256SUMS.txt` lists their checksums:

  ```sh
  gh attestation verify md-wingman-0.1.0-macos-arm64.dmg --repo deanberris/md-wingman
  shasum -a 256 -c SHA256SUMS.txt --ignore-missing
  ```

If you'd rather not approve an unsigned app, build it from source as above: an app you build yourself isn't quarantined,
so none of this applies. Signed and notarized builds will come once the app is ready to package.

### Updates

Every version after 0.1.0 looks for a new release on GitHub 30 seconds after it opens and once a day after that.
It never interrupts you: the only sign is a note at the right of the status bar.

- **A downloaded build** fetches the new version in the background and checks it before keeping it: the zip must match
  its checksum in the release's `SHA256SUMS.txt`, the app inside must pass `codesign --verify --strict --deep` and have
  md-wingman's bundle identifier and the expected version, and once releases are signed with a Developer ID, it must be
  signed by the same team. Then the status bar says **↑ 0.2.0 ready · restart**. The update installs when you quit, or
  right away if you click that note or choose md-wingman ▸ Restart to Update, which asks about unsaved changes first,
  as quitting does. Updates don't need approving in Privacy & Security, because the app downloads them itself rather
  than through a browser, so macOS doesn't quarantine them.
- **A build from source** (`scripts/install.sh`) doesn't replace itself with someone else's binary. The status bar says
  **↑ 0.2.0 is out**; clicking it opens the release notes. Update with `git pull` and `scripts/install.sh`.
- A downloaded app that runs from the disk image, or that macOS runs from a temporary copy because it was never moved
  to Applications, can't replace itself. It says so when you check, and works normally otherwise.

md-wingman ▸ Check for Updates… checks now and says what it found. md-wingman ▸ Check for Updates Automatically turns
the daily check off or on. Set `update_prereleases` to `false` in the settings to skip releases GitHub marks as
pre-releases, which every unsigned build is. What the updater did is in the log (`update` lines), and the installer's
own output in `~/Library/Logs/md-wingman/update.log`. Version 0.1.0 has no updater, so
update from it by hand once.

#### Making a release

Push a tag that matches the version in `Cargo.toml`, such as `v0.1.0`, or publish a release with that new tag on main
from github.com (Releases ▸ Draft a new release). `.github/workflows/release.yml` builds the app with
`scripts/package.sh`, makes a zip and a drag-to-Applications disk image (`scripts/make-dmg.sh`), attests them, and
publishes a pre-release with checksums and install notes from `.github/release-notes/`. Pull requests that change the
release path run the same build without publishing. Once the repository has the Developer ID and notary secrets listed
at the top of the workflow, releases are signed with Developer ID, notarized and stapled instead, with no other change.
Release builds are compiled with `WINGMAN_DISTRIBUTION=github-release`, which lets them install updates themselves.

### Using the assistant

Select a passage, or just put the cursor in a paragraph, then press ⌘E to copy-edit, ⇧⌘C to fact-check or ⇧⌘R to find
references (the buttons at the top of the sidebar do the same). Suggested edits are underlined in the text and listed in
the sidebar, where you can accept or dismiss each one, or accept them all. Fact-checked claims are shaded by verdict and
come with sources. Each reference can be cited right after the claim it backs, as a footnote (with the full citation
added at the end of the document) or as an inline link. Click a card to jump to its text. Set `WINGMAN_FAKE=1` to try
the flow with canned replies, without calling Claude.

Findings stay with the text they are about. Edit around them and they follow it; delete the text and they disappear, and
undo brings them back. Accepting edits, alone or all at once, is a single step that ⌘Z takes back, suggestions included.

Fact-checks are kept after you close their card. They are listed under "Fact-checks in this document", show up under "At
the cursor" when you are in the claim's text, and are saved, so they are still there when you reopen the file. They are
stored outside the document, in `~/Library/Application Support/md-wingman/fact-checks/`.

### Checking as you write

Turn on **As you write** (⇧⌘K, or the button at the top of the sidebar) and md-wingman copy-edits and fact-checks
paragraphs on its own. It waits until you stop typing for a moment (3 seconds by default), so a burst of dictation is
checked once rather than word by word. Then it checks one paragraph at a time and shows what it finds under
"Suggestions" and "Fact-checks in this document".

To keep requests down:

- Only new or changed paragraphs are checked. What was already in the document when you turned it on or opened the file
  counts as checked, and the sidebar buttons check those paragraphs when you ask.
- The paragraph you are writing is checked once it ends a sentence.
- Headings, code, tables and short lines are skipped, and so is a blog post's front matter.
- If you change a paragraph while it is being checked, that check is cancelled and redone after your next pause.
- Accepting a suggestion doesn't count as a change that needs checking again.

### Jev pre-filter

With [Jev](https://docs.typesafe.ai), TypeSafe's scoring model, checking as you write spends Claude requests only where
they are needed. Before checking a paragraph, md-wingman asks Jev to grade how much it needs a copy-edit, a fact-check
and references. It acts only on grades above 66%, and that includes finding references, which it doesn't do without Jev.
Grading a paragraph costs a fraction of a cent. The status bar shows the latest grades.

Turn it on with the **Jev pre-filter** button in the sidebar, or from Assistant ▸ Jev Pre-filter. The first time, it
asks for your TypeSafe API key ([console.typesafe.ai/keys](https://console.typesafe.ai/keys)). The key is stored in
[md-wingman's own keychain](#where-your-keys-are-kept), never in the settings file. To change or remove it, use
Assistant ▸ Set TypeSafe API Key…. If TypeSafe rejects the key, checking pauses until you set a new one. If Jev is busy,
it waits and tries again.

### Where your keys are kept

The TypeSafe key and the model providers' keys and tokens live in a keychain of md-wingman's own, not in your login keychain:
`~/Library/Application Support/md-wingman/keychain/md-wingman.keychain-db`. It is an ordinary macOS keychain file,
encrypted with a random password that md-wingman makes up and keeps beside it in `keychain-password`, a file only your
account can read. md-wingman unlocks the keychain itself whenever it reads or saves a key and locks it again straight
after, so macOS never asks you for anything: not at launch, and not after a rebuild or an update, however the app is
signed. The keychain isn't on your keychain search list, so Keychain Access and other apps don't show it.

What this does and doesn't protect: the keys are encrypted on disk and out of the way of anything that goes through
your login keychain, but a program running as you that reads both files can unlock the keychain, the same as it could
read any other file of yours. Keeping the password where only md-wingman can get at it needs a Developer ID signature,
which will come with packaged releases.

If you used an earlier version, your keys were in the login keychain under "md-wingman". The first time md-wingman
needs one, it moves it to its own keychain and deletes it from the login keychain; macOS may ask for access to the
login keychain that one last time. To start afresh, quit md-wingman and delete the `keychain` folder: the keys are
gone, and you enter them again in the app.

### Reviewing the whole document

Assistant ▸ Review Whole Document (⇧⌘D) copy-edits, fact-checks and finds references for the whole post at once, in the
background, while you keep writing. Its findings are anchored to the text like any others and listed under "Suggestions"
and "Fact-checks in this document". A long post is reviewed in parts, split between paragraphs: each part goes with the
whole post as context when that fits, or else with the post's headings and the text just before and after it. A
paragraph you change while the review runs is reviewed again as it is now, and paragraphs it has reviewed aren't checked
again as you write.

It never starts by itself. With checking as you write and the Jev pre-filter on, Jev also grades now and then whether
the draft looks ready for a full look-over: a complete draft, its structure settled. It asks only after you pause for 30
seconds, only once a post has a few paragraphs, and again only after the post has changed. Above 66%, the sidebar
suggests a review, with a button to start it and **Not now** to put it away until you've written more.

### Appearance and fonts

Click **Aa** at the top of the sidebar, or choose View ▸ Appearance and Fonts…, to pick light, dark or system mode
(which follows macOS), the editor's monospace font and size, and the preview's reading font. Only fonts installed on
your Mac are offered. View ▸ Toggle Dark Mode switches modes, and ⌘= / ⌘− / ⌘0 change the editor's text size. The ruler
stays at its column whatever the font.

### Formatting

Select some text and right-click to style it with Markdown in place: bold, italic, strikethrough, inline code or a link,
or, from the Paragraph submenu, a heading, quote, list or code block for every line the selection touches. The Format
menu has the same commands. Each one toggles, so applying it again takes it off, and each is one step for ⌘Z. With
nothing selected, the word under the cursor is styled. A link uses the URL on the clipboard when there is one; otherwise
`url` is selected, ready to type over.

Help ▸ Markdown Guide (⌘/), or the **?** at the top of the sidebar, opens a quick reference to Markdown in the sidebar:
emphasis, links, images, footnotes, headings, lists, quotes, code, rules and tables, with the shortcuts that type them.
It opens only when you ask, and the cursor stays in your text. ⌘/ again, or ×, puts it away.

### Projects: a folder of Markdown files

File ▸ Open Folder… (⌥⌘O), or `md-wingman FOLDER`, opens a folder as a project. A **Files** pane beside the editor lists
its Markdown files (`.md`, `.markdown`, `.mdx`) under their folders, with a filter that matches names and titles; a click
opens a file. ⇧⌘E, or **Files** in the toolbar, hides the pane and brings it back, and the folder comes back at the next
launch. Nothing is added to the folder, and a file with unsaved changes is never left or written without your say: save
it first.

Links between the files are plain Markdown, `[text](other.md#section)`, so the posts read the same anywhere else. A
section is named as GitHub and most site generators name it: the heading in lower case, without punctuation, with
hyphens for spaces.

- **Following a link.** Click it in the preview, ⌘-click it in the editor, or press ⌥⏎ with the cursor in it. A link to
  another file opens it at the section named, `#section` goes to the heading in the same file, and ⌥⌘← goes back.
- **Writing a link.** After `](`, a menu at the caret offers the files of the folder, narrowed by what you type; after
  `#`, the sections of the file named (or of this one). Typing `[[` looks a file or section up by name and writes a
  plain link to it, text and all. ⏎ takes the suggestion and Esc puts the menu away. It opens only while a link is being
  written, so writing anything else goes on as ever. Section links within one document work without a folder too.
- **Keeping links whole.** Under the files, the pane says which files link to the one open, and which of its own links
  name a file or section that isn't there. A click goes to the link.

The folder is read in the background, and again when you save and when the window comes back to the front.

### Keys

| Keys | Action |
|---|---|
| ⌘N / ⌘O / ⌘S / ⇧⌘S | New / Open / Save / Save As |
| ⌥⌘O / ⇧⌘E | Open a folder as a project / show or hide its files |
| ⌥⏎ / ⌥⌘← | Follow the link under the cursor / go back |
| ⌘P | Switch between raw Markdown and the preview |
| ⇧⌘O | Show or hide the outline beside the preview |
| ⌘E | Copy-edit the selection, or the paragraph under the cursor |
| ⇧⌘C | Fact-check the selection, or the paragraph under the cursor |
| ⇧⌘R | Find references for the selection, or the paragraph under the cursor |
| ⇧⌘D | Review the whole document |
| ⇧⌘K | Check as you write, on or off |
| ⌘= / ⌘− / ⌘0 | Bigger / smaller / default editor text |
| ⌘B / ⌘I / ⇧⌘X | Bold / italic / strikethrough the selection |
| ⌘K | Make the selection a link |
| ⌘/ | Markdown quick reference, open or closed |
| ⌥⌘Q | Reflow the paragraph (or selection) to the ruler column |
| ⌘Z / ⇧⌘Z | Undo / Redo |
| ⌘Q | Quit |

md-wingman ▸ About md-wingman shows the version, the contributors, the license and links to this repository, the
website and the maintainer's GitHub Sponsors page.

### Settings

Settings live in `~/Library/Application Support/md-wingman/settings.json`. The
app writes the file when you change something from the menus or drag the
divider, and you can edit it by hand. Missing fields take their defaults.

```json
{
  "ruler_column": 120,
  "show_ruler": true,
  "wrap_at_ruler": true,
  "assistant_fraction": 0.382,
  "continuous": false,
  "continuous_delay_ms": 3000,
  "continuous_fact_check": true,
  "jev_prefilter": false,
  "jev_threshold": 0.66,
  "jev_model": "jev-1.14.0",
  "appearance": "system",
  "editor_font": null,
  "editor_font_size": 14,
  "preview_font": null,
  "project": null,
  "show_files": true,
  "setup_done": false,
  "check_for_updates": true,
  "update_prereleases": true
}
```

`wrap_at_ruler` soft-wraps text at the ruler instead of at the window edge.
`assistant_fraction` is the assistant pane's share of the window width. The
default splits the window at the golden ratio, and dragging the divider
changes it. `continuous` turns on checking as you write.
`continuous_delay_ms` is how long typing must pause before a check. Set
`continuous_fact_check` to `false` to copy-edit only, since fact-checks search
the web and take longer. `jev_threshold` is the grade, from 0 to 1, that a
paragraph must score above for the pre-filter to act on it. `appearance` is
`"system"`, `"light"` or `"dark"`. `project` is the folder last opened as a
[project](#projects-a-folder-of-markdown-files), and `show_files` whether its files are listed beside the editor.
`setup_done` is set once you finish setup with Claude Code signed in, so setup stops opening at launch.
`check_for_updates` and `update_prereleases` are described under [Updates](#updates). A `null` font means the default:
Menlo for
the editor and the system font for the preview.

### Logs

md-wingman keeps one log for the app and its assistant service, at
`~/Library/Logs/md-wingman/md-wingman.log` (Console.app shows it too). Help ▸
Show Log File reveals it in Finder, ready to attach to a bug report. It records
startup, the assistant service starting and stopping, sign-in mode, every check
(how long it took, how many turns, its cost and tokens, or why it failed), Jev's
grades against the threshold, and errors. It rotates by itself at 5 MB and
keeps the three before it as `md-wingman.log.1` (newest) to `.3`.

If md-wingman crashes (a panic in the app, or the assistant service crashing
or stopping unexpectedly), it writes a crash report to
`~/Library/Logs/md-wingman/crashes/`, with the stack trace and the log lines
before it, and keeps the last ten. The next launch says so in the status bar,
without interrupting. Help ▸ Report a Problem… opens a new GitHub issue with the
version and system filled in, and shows the files to attach. Help ▸ Show Crash
Reports finds them later. Crashes a panic can't catch, such as a segfault, end up
in macOS's own reports (`~/Library/Logs/DiagnosticReports`), and the next launch
mentions those too.

The log and crash reports never hold the TypeSafe key, API keys or sign-in tokens, and they leave
out your writing: a passage appears only as its length and a short fingerprint.

- Help ▸ Verbose Logging (or `"verbose_logging": true`) adds debug detail, such as each tool Claude uses and each grade
  Jev skips.
- `WINGMAN_LOG=error|warn|info|debug|trace` sets the level for one run, and wins over the setting.
- `WINGMAN_LOG_TEXT=1` puts the text of passages in the log too, for debugging. Don't share a log made this way unless
  you're happy to share the writing in it.
- `WINGMAN_LOG_FILE=path` writes it somewhere else.

### Try the assistant without the app

```sh
cd service && bun install && bun run build && cd ..
cargo run -p wingman-client --example wingman -- fact-check "The Eiffel Tower opened in 1899."
```

## Tests

```sh
cargo test --workspace          # unit tests and the headless UI tests
cd service && bun test          # the assistant service
```

The UI tests (`crates/md-wingman/src/ui_tests/`) open the real window
headlessly with gpui's test harness and drive it with clicks, typing and
shortcuts. A scripted assistant stands in for the service and a fake Jev for
TypeSafe, so they need no Claude login, TypeSafe key or keychain, and the
pause before checking as you write runs on the test clock. CI runs all of it
on macOS for every pull request.

## Layout

- `crates/md-wingman`: the app, built with [gpui](https://gpui.rs) and [gpui-component](https://github.com/longbridge/gpui-component)
- `crates/wingman-client`: Rust client for the assistant service
- `crates/wingman-log`: the log file: levels, rotation, keeping secrets and writing out of it
- `service/`: the assistant service, in TypeScript on the Claude Agent SDK
- `site/`: the [project website](https://md-wingman.dev/), published to GitHub Pages by `.github/workflows/pages.yml`
- `docs/`: [architecture](docs/architecture.md) and the [UI toolkit choice](docs/toolkit-choice.md)

## Roadmap

Work is tracked in GitHub Issues:

- [#1](../../issues/1) Roadmap for the first version
- [#2](../../issues/2) Background service spike and UI toolkit choice
- [#3](../../issues/3) Minimal editor with raw/preview toggle
- [#4](../../issues/4) Copy-editing and fact-checking
- [#5](../../issues/5) Reference lookup

## Contributing

The project is at an early stage. If you are interested, the issues above
are the best place to follow along or start a discussion.

If md-wingman is useful to you, you can support its development through
[GitHub Sponsors](https://github.com/sponsors/deanberris).

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
