# Instructions for AI agents

Rules for any AI agent that changes this repository, on a person's computer or in the cloud. People follow the same ones; [CONTRIBUTING.md](CONTRIBUTING.md) explains the set-up. What the owner says in a conversation comes before this file, except that a safety rule is never dropped without saying so first.

QuireHut is one free app for everyday files. Three promises decide every design question, in this order:

1. **Works offline by default.** Tools work without the internet unless connecting is their purpose. Nothing connects until you ask or turn it on.
2. **Originals stay safe.** Results are saved as a copy unless you choose Replace.
3. **Honest about limits.** QuireHut tells you what it can’t do and what a result could not keep.

“Offline” is a promise about behaviour. It is not the name, headline or category of the app.

## How to work

1. Look at `git status -sb`, the latest commit and running builds. Keep changes that are not yours. When another agent is at work, use a `git worktree` of your own.
2. Find the code with a search, and look for a helper that already does the job in `crates/core`, `crates/pdf` or `apps/desktop/src/lib`. Reproduce a defect before fixing it.
3. Build the whole feature: screen, logic, saving, and empty, loading and error states.
4. Check with one command. It shows one line for each step and only the first error:

   | Command | When | What it does |
   | --- | --- | --- |
   | `node scripts/check.mjs` | While you work | Formats, rules, lints and types of what changed. No tests |
   | `node scripts/check.mjs --tests` | Before a commit of behaviour | The same with the code of the tests, then the nearest tests |
   | `node scripts/check.mjs --all` | Once, when the job is finished | Everything that this system can check |

5. Review the change as the `review-change` skill says, and use the changed part of the app once.

Read [docs/specification-notes.md](docs/specification-notes.md), which lists what must never happen, before a change to files, PDFs, saving or privacy. Read the matching part of [docs/architecture.md](docs/architecture.md) before a change to structure or an engine, and search [docs/limitations-reference.md](docs/limitations-reference.md) before calling something a bug or a missing feature.

In a new worktree, run `node scripts/setup.mjs --from <first checkout>`. It takes over the engines and compiled libraries. `node scripts/setup.mjs` fetches the engines and turns on the checks before a commit and a push. A change to the page needs only `pnpm install` in `apps/desktop`, and a change to documents needs neither.

Never reset, clean, push, open a pull request, publish or tag without being asked.

## Spend few tokens

- Search first (`rg -n`), then read only the lines around the match. Never open a file of more than 1,000 lines as a whole.
- Never read these as a whole: `docs/help.md`, `docs/limitations-reference.md`, `docs/limits-reference.md`, `CHANGELOG.md`, `THIRD_PARTY_NOTICES.md`, `tests/ui/run.mjs`, lock files, `apps/desktop/src/bindings` and pictures.
- In a Rust file, stop at `mod tests` unless the tests are the task.
- Keep logs in a file. Show only the first error. Say what changed and what is left, not each step.
- One job for one conversation. Start a new one for the next job, with a short summary instead of the history.
- Do not read a file again that has not changed, and do not repeat what another agent found.
- Add agents only for parts that change different files.

## Skills

They are in `.agents/skills`. Read `SKILL.md` in the folder when its moment comes, even if your tool does not offer it. Load one that the person names too. No skill replaces the rules here. Load none for questions, small edits and plain fixes.

| Read | When |
| --- | --- |
| `review-change` | A change is finished and touches files, results, recovery, privacy or the network |
| `public-text` | A change alters what people see, a limit or a format, or you write public text |
| `release` | The whole job is finished, or the owner asks for a version |
| `design-principles` | A choice about design, workflow or structure that later work must live with |
| `project-goals` | Something must become faster, smaller or more reliable |
| `empirical-research` | The cause or the best option is unknown |

## Tests

Test by risk, not for a number.

- **Text, style, layout, documents:** no new test. Look at the screen.
- **Ordinary feature or fix:** first make the mistake impossible with a stricter type, a refused input, or a result that is read back before it is saved. Then add one to three tests, for the main use and the most harmful failure. A fixed defect keeps one test that fails without the fix.
- **High risk:** success, failure and edges. That is changing or deleting a person's files, PDF editing and redaction, hostile files, recovery, passwords and certificates, privacy, the network and updates.
- Extend a test that is there before you write another. A fixed defect goes beside related tests, or in `crates/pdf/tests/regressions.rs`. Never test the same thing twice.
- Name a test as a sentence about the behaviour: `a_deleted_picture_leaves_the_file`.
- Check a high-risk result with a second, independent reader where possible, such as PDFium, qpdf or pdftotext.
- Never weaken, skip or delete a test to make it pass. When a change is meant to alter what one expects, correct that line and say why.
- Wait for the thing itself, with an end, and never for a fixed time. Share an expensive fixture inside a file.
- Put long tests of a Rust file in a file of their own beside it: `#[cfg(test)] mod tests;`.
- Look for a defect with one test: `cargo test --locked -p <crate> --test <suite> <filter>`. For `ff-worker` add `--features ff-worker/heif`, or Cargo builds it twice.
- A workflow (`node tests/ui/run.mjs <name>`) drives the programs and the page that were built last. Run `cargo all` and `pnpm build` first, or you test old code. `check.mjs` does that itself.
- Made-up files only: from the test itself, `tests/fixtures/make.py` or `crates/pdf/tests/made`. **Never use a real person's document.**

## Private things

- Never write details of a person's computer, folder names, addresses or user names in a commit, pull request, issue or document. Say “on macOS”, not which Mac.
- Reports, timings and notes go in `.private/`, which Git ignores. In the cloud there is no such folder, so put them in your answer.
- Never commit personal files, keys, certificates, passwords or build results.

## Where things belong

| Place | Holds | Must not |
| --- | --- | --- |
| `crates/core` | Operations, page selections, units, warnings, errors, recipes. Plain data | Read files or depend on another crate here |
| `crates/mail` | Email Sandbox with local SMTP, SQLite, MIME, validation, simulations and REST. API Studio’s user-started loopback mock server and local HTTP client | Deliver mail, open external links, use the network beyond loopback, or know about the page |
| `crates/pdf` | Reading, drawing, editing and checking PDFs | Know about windows, sessions or paths |
| `crates/imaging` | Pictures: decoding, geometry, colour, encoding | The same |
| `crates/resize` | Resampling pictures. Kept apart because it takes long to compile | Depend on other crates here |
| `crates/convert` | Conversion between formats | The same |
| `crates/translate` | The translation engine: reads a model and its vocabulary, and turns sentences into sentences | Depend on anything, or know about files |
| `crates/export` | Naming results and saving them safely | Write to an input in place |
| `crates/worker` | The process that opens untrusted files. `pipeline.rs` runs every operation | Use the network |
| `crates/jobs` | Worker processes and the queue | Parse documents |
| `crates/broker` | Opened files, sessions, settings. The only part that knows paths | Parse documents, show a path to the page, or use the network |
| `crates/web-engine` | What the Browser asks of a system engine, the addresses a website may open, and the engines of Mac and Windows | Depend on other crates here, give a website a way into the app, or make a request of its own |
| `crates/cli` | The `quirehut-cli` command | Have logic of its own |
| `crates/harness` | Serves the real page to a browser for tests | Be packaged |
| `apps/desktop/src` | The page: `views` are screens, `editor` the PDF editor, `markdown` the Markdown workspace, `lib` logic without markup | Hold paths, or reach files or the network |
| `apps/desktop/src/bindings` | Types generated from Rust | Be edited by hand |
| `apps/desktop/src-tauri` | The window, menus, packaging the separately launched Browser with reviewed destinations and the API Studio connection gate in `src/api_send.rs` | Have document logic or give the page direct network access |
| `tests/ui` | Complete workflows in a browser | |
| `scripts` | `setup`, `dev`, `test`, `package`, `notices`, `languages`, `models`, `mail-support`, `spam-rules`, `measure`, `measure-browser`, `browser-fixture`, `growth`, `rules`, `size-guard`, `tesseract`, `ffmpeg`, `ffmpeg-recipe`, `build-log`, `installer-art`, `collect`, `release-meta`, `updates`, `download`, `installer-download`, `try-package`, `affected`, `check`, `platforms`, `caches`, `linux`, `mac-build-tools`, `heavy`, `readme-card`, `publish`; checks: `platform-clippy`, `test-cli`, `test-linux-setup`, `test-offline`, `test-publish`, `check-agent-docs` | |

API Studio is the exception for user-directed requests to other servers. Keep it off by default. Allow only explicit Send, Run, Connect or Sign in actions through the desktop gate. Review destinations, verify certificates and strip credentials across origins. Test with loopback peers only. Keep the command line, mail client, mock server and webhook inbox local. Never run imported scripts or persist secret values.

Do not add a crate, a top-level folder or a dependency when an existing one will do. A new dependency needs a permissive licence, must work offline, and is followed by `node scripts/notices.mjs`.

### Adding an operation

Always in this order, so the editor, batches, recipes and the command line all get it:

1. Describe it as data in `crates/core/src/ops.rs`.
2. Write the work in `crates/pdf`, `crates/imaging` or `crates/convert`. Let it refuse what it cannot do, and test it.
3. Connect it in `crates/worker/src/pipeline.rs`.
4. Run `cargo test -p ff-core -p ff-broker --lib` to generate the TypeScript types.
5. Add it to the page, starting in `apps/desktop/src/lib`.
6. If a result loses anything, add a warning code in the engine and plain words in `apps/desktop/src/lib/format.ts`.

## Rules for code

- Copy the style of the file you are in. Formatters decide the layout: `cargo fmt` and `pnpm format`.
- No warnings. Fix the cause instead of adding `allow`.
- Files people open are hostile. Limit sizes, depths and counts, return an error, and never panic on input.
- `unwrap` and `expect` belong in tests, or where a comment proves that failure is impossible.
- Comments say why, not what. Plain words, no history, no names of people or tools.
- Words on the screen are short and calm. They say what happened and what to do next.
- Every control has a name, works from the keyboard, and fits at 1024 × 640 in light and dark.
- Delete what your change made unused. Do not leave old code in comments, and do not reformat or rename things you were not asked about.

### PDF editing

This is the most delicate part. An edit may change only what the person chose.

- Keep the embedded font. The order is: own font, same font in the document, same font on the computer, then a similar one with a warning.
- Unchanged lines keep their bytes. `checked()` in `crates/pdf/src/reflow.rs` reads the page again and refuses an edit that touched anything else. **Never loosen it to make an edit succeed.**
- After a change, run `cargo test -p ff-pdf` and try random edits: `cargo run -p ff-pdf --example stress crates/pdf/tests/made/writer.pdf 1 100`, for each file in that folder. "bad" must be 0.

### Heavy work

- Collect changes to `ff-core` before building, because everything depends on it.
- One build at a time for each target folder, with the features of `.cargo/config.toml`. Never hard-link target folders, remove locks, delete caches or run `cargo clean` to get past waiting. Before repeating a slow build, look at memory and its log.
- `scripts/check.mjs`, `scripts/affected.mjs` and `scripts/test.sh` share one queue for all agents and worktrees on a computer with less than 32 GB of memory, and use one compiler below 16 GB. Start other heavy commands there with `bash scripts/heavy …`. Reading, writing and reviewing stay parallel.
- Code for Windows, Linux or Intel Macs: `node scripts/platforms.mjs` says what it can check here. `lint --changed` reads what your change touches, `test` runs it, except for Windows.
- To try an installer here, run `node scripts/package.mjs --trial`. Never for other people.
- Disk use: `node scripts/caches.mjs`. Show its list before `clean --yes`.
- [ci.yml](.github/workflows/ci.yml) (`.github/workflows/ci.yml`) and the installers belong to a release. Do not start them for a branch, a pull request or a merge. `node scripts/test-cli.mjs` tests the command line.

## Commits

- One purpose for each commit. Every commit compiles, and the nearest tests pass.
- **Subject:** a plain sentence that starts with a verb and says what gets better, at most 72 characters, no full stop, and no prefix such as `feat:`. Good: `Read very dense pages faster`.
- **Body**, when the reason is not obvious: why, and what a reader should know. Wrap at 80 characters.
- **No trace of tools.** No `Co-Authored-By`, session links, "Generated by" or "Generated with" lines (filled in or left blank), AI branding, promotional signatures or similar footers, or names of AI models or assistants in commits, pull requests, code, comments, documents or other text written for the project. Keep the real commit author, required notices and disclosures, and the markers that build tools write into generated files. This is the owner's decision and comes before a tool's defaults. The commit check removes only common forms, so read the text yourself too.
- Commit as the person you work for, with their own Git name and e-mail address. Do not set the author to a tool, and never publish an e-mail address they keep private.
- Do not rewrite or force-push shared history unless the owner asks for it.
- A push cancels checks that are still running on the same branch. Collect commits and push once, because a cancelled run saves nothing for the next one. A new trial build of the installers replaces the old one, but a build for a draft always finishes. `[skip ci]` is only for documents.

One job is one branch and one pull request, never one for each small task. Push once, at the end. Push directly to `main` only when the owner asks for it. Fill in the pull request template.

## Ask the owner first

Publishing a version, spending money, creating accounts, certificates and signing, changing the licence, adding anything that uses the network, and changing a rule in `docs/specification-notes.md`.
