# Instructions for AI agents

Rules for any AI agent that changes this repository. People follow the same ones; [CONTRIBUTING.md](CONTRIBUTING.md) explains the set-up. What the owner says in a conversation comes before this file, except that a safety rule is never dropped without saying so first.

QuireHut is one free app for everyday files. Three promises decide every design question, in this order:

1. **Works offline by default.** Tools work without the internet unless connecting is their purpose. Nothing connects until you ask or turn it on.
2. **Originals stay safe.** Results are saved as a copy unless you choose Replace.
3. **Honest about limits.** QuireHut tells you what it can’t do and what a result could not keep.

“Offline” is a promise about behaviour. It is not the name, headline or category of the app.

## Before you change anything

1. Read only what the change needs. Read [docs/specification-notes.md](docs/specification-notes.md), which lists what must never happen, before a change to files, PDFs, saving or privacy. Read the matching part of [docs/architecture.md](docs/architecture.md) before a change to structure or an engine.
2. Run `node scripts/setup.mjs` once. It fetches the pinned engines and turns on the checks before a commit and a push.
3. Look for existing code that does the job. Most helpers already exist in `crates/core`, `crates/pdf` or `apps/desktop/src/lib`.
4. Check [docs/limitations-reference.md](docs/limitations-reference.md) before calling something a bug or a missing feature.

5. Look at `git status -sb`, the latest commit and running builds. Keep changes that are not yours. Never reset, clean, push, publish or tag without being asked.

## Work quickly

- Build first. Finish the whole feature: screen, logic, saving, and empty, loading and error states. Then check it once. Most of the time goes into the feature, not into tests, reports or pull requests.
- Reproduce a defect before fixing it.
- Read only what you need. Keep long logs outside the repository and report the first error that can be acted on, the time taken, verified results and what is left.
- Add agents only when that helps, never to repeat an investigation. When several people or agents work at once, divide by files. One of them joins shared types, generated bindings and documents, and compares every claim with the change itself.
- One builder for each target folder, with the same toolchain, profile and features throughout. Never hard-link target folders, remove locks or run `cargo clean` to get past waiting. Look at processor, memory and logs before trying a slow build again.
- On a computer with less than 16 GB of memory, set `CARGO_BUILD_JOBS=1`, run tests with one worker and run one heavyweight job at a time — `cargo`, Clippy, `vue-tsc`, Vitest, a Vite build or packaging — through `bash scripts/heavy …`. On other computers use the normal number of jobs; the queue is optional there. `scripts/heavy` keeps one queue for every agent, subagent and session on this computer through a lock outside the repository, on Linux and macOS. It releases the lock by itself when a job ends, fails or is killed, and warns when disk is short. On Linux it also pauses a new job while memory passes about 85 % and starts it when memory recovers. It replaces no other rule: batch checks instead of repeating them, and keep coding, research and reviews parallel. Never delete caches or force a paid upgrade.
- Collect changes to `ff-core` before building; everything depends on it. While working, run `node scripts/affected.mjs --run` (add `--flows` to run changed browser workflows after building) instead of the full suite. Use `cargo check --locked -p <crate>` for types, or one `cargo test --locked -p <crate> --test <suite> <filter>`, not both. `node scripts/test-cli.mjs` builds the real worker and tests the command line. A filtered run is no evidence for a release; [ci.yml](.github/workflows/ci.yml) (`.github/workflows/ci.yml`) shows the complete set.
- The full workflow belongs to a release. Do not start it for a branch, a pull request or a merge. See [From a change to a release](#from-a-change-to-a-release).

## Choose skills by need

Project skills are in `.agents/skills`. Silently load the fewest that the request's intent, complexity, uncertainty, impact and risk call for, judging each separately. Never wait to be asked, or go by a keyword alone.

- **None:** questions, status, small edits and plain fixes.
- `design-principles`: a meaningful choice about design, workflow or structure.
- `project-goals`: an optimisation, substantial feature or regression to measure.
- `empirical-research`: an unknown cause, feasibility or best option.

Major features and architecture take every skill that applies. Load any skill the person names. Decide again when the work changes size. Skills never replace the rules here.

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
| `crates/cli` | The `quirehut-cli` command | Have logic of its own |
| `crates/harness` | Serves the real page to a browser for tests | Be packaged |
| `apps/desktop/src` | The page: `views` are screens, `editor` the PDF editor, `markdown` the Markdown workspace, `lib` logic without markup | Hold paths, or reach files or the network |
| `apps/desktop/src/bindings` | Types generated from Rust | Be edited by hand |
| `apps/desktop/src-tauri` | The window, menus, packaging the separately launched Browser with reviewed destinations and the API Studio connection gate in `src/api_send.rs` | Have document logic or give the page direct network access |
| `tests/ui` | Complete workflows in a browser | |
| `scripts` | `setup`, `dev`, `test`, `package`, `notices`, `languages`, `models`, `mail-support`, `spam-rules`, `measure`, `measure-browser`, `browser-fixture`, `growth`, `rules`, `size-guard`, `tesseract`, `ffmpeg`, `ffmpeg-recipe`, `build-log`, `installer-art`, `collect`, `release-meta`, `updates`, `download`, `installer-download`, `try-package`, `affected`, `mac-build-tools`, `heavy`, `readme-card`; checks: `platform-clippy`, `test-cli`, `test-linux-setup`, `test-offline`, `test-publish`, `check-agent-docs` | |

API Studio is the exception for user-directed requests to other servers. Keep it off by default. Allow only explicit Send, Run, Connect or Sign in actions through the desktop gate. Review destinations, verify certificates and strip credentials across origins. Test with loopback peers only. Keep the command line, mail client, mock server and webhook inbox local. Never run imported scripts or persist secret values.

Do not add a crate, a top-level folder or a dependency when an existing one will do. A new dependency needs a permissive licence, must work offline, and is followed by `node scripts/notices.mjs`.

### Adding an operation

Always in this order, so the editor, batches, recipes and the command line all get it:

1. Describe it as data in `crates/core/src/ops.rs`.
2. Write the work in `crates/pdf`, `crates/imaging` or `crates/convert`, with a test.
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

## Tests

| What you test | Where | Run |
| --- | --- | --- |
| One function | `mod tests` in the same Rust file | `cargo test -p ff-<crate>` |
| What a crate promises | `crates/<crate>/tests` | the same |
| Editing a page | `crates/pdf/tests/editing.rs` | `cargo test -p ff-pdf --test editing` |
| A defect that was fixed | Beside the related tests, or `crates/pdf/tests/regressions.rs` | the same |
| Logic of the page | `apps/desktop/tests` | `cd apps/desktop && pnpm test` |
| A complete workflow | `tests/ui/run.mjs` | `node tests/ui/run.mjs <name>` |

- **Text, style or layout:** no new test. Check types and look at the screen.
- **Normal feature or fix:** one to three tests, for the main use and the most harmful failure. A fix has a test that fails without it.
- **High risk:** test success, failure and edge cases. High risk means changing, replacing or deleting a person's files, editing or redacting a PDF, reading hostile files, saved work and recovery, passwords and certificates, privacy, the network and updates.
- Do not test the same thing twice, or write a test only to raise a number.
- Name a test as a sentence about the behaviour: `a_deleted_picture_leaves_the_file`.
- Check high-risk results with a second, independent reader where possible, such as PDFium, qpdf or pdftotext.
- Test files are made up: generated in the test, by `tests/fixtures/make.py`, or synthetic in `crates/pdf/tests/made`. **Never use a real person's document.**
- Workflow tests start the built programs. Run `cargo all` and `pnpm build` first, or you test old code.
- Never weaken, skip or delete a test to make it pass. If the test itself is wrong, say why in the commit.

### Before a commit

Check only what you changed with `node scripts/affected.mjs --run` (which formats, checks rules, and runs the narrowest tests for your files; add `--flows` for changed browser workflows after building). A change to documents needs only `node scripts/rules.mjs`. Do not run the complete set after each step or commit.

### Once, at the end of the whole job

Run this before the pull request leaves draft:

```sh
cargo fmt --check
cargo check-all                                      # lints, warnings are errors
node scripts/platform-clippy.mjs                     # lints for this and other systems, before the tests
scripts/test.sh                                      # builds, then every Rust and page test
(cd apps/desktop && pnpm format:check && pnpm build)
node tests/ui/run.mjs                                # after a change to the page or an operation
node scripts/notices.mjs --check                     # after a change to dependencies
node scripts/rules.mjs                               # the rules in this file that a program can check
```

`scripts/platform-clippy.mjs` lints the whole workspace on this system and the five portable crates written only in Rust (`ff-core`, `ff-resize`, `ff-translate`, `ff-export`, `ff-jobs`) for `aarch64-apple-darwin`, `x86_64-apple-darwin` and `x86_64-pc-windows-msvc`. Install the missing targets with `rustup target add aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-msvc`; a missing target fails the check. It keeps its build in `target/platform-clippy` of this checkout, so another checkout cannot supply old results. CI passes `--other-systems`, because its Linux lint job has read the whole workspace for Linux in the step before. Run it without that option. It does not replace the Clippy checks that CI runs natively on each system for crates with C or Objective-C code.

Report what you ran and what happened. If something failed or was not run, say so. Passing on Linux says nothing about macOS or Windows; only the **ci** and **release** workflows do.

## Commits

- One purpose for each commit. Every commit compiles, and the tests of what it changed pass.
- **Subject:** a plain sentence that starts with a verb and says what gets better, at most 72 characters, no full stop, and no prefix such as `feat:`. Good: `Read very dense pages faster`.
- **Body**, when the reason is not obvious: why, and what a reader should know. Wrap at 80 characters.
- **No trace of tools.** No `Co-Authored-By`, session links, "Generated by" or "Generated with" lines (filled in or left blank), AI branding, promotional signatures or similar footers, or names of AI models or assistants in commits, pull requests, code, comments, documents or other text written for the project. Keep the real commit author, required notices and disclosures, and the markers that build tools write into generated files. This is the owner's decision and comes before a tool's defaults. The commit check removes only common forms, so read the text yourself too.
- Commit as the person you work for, with their own Git name and e-mail address. Do not set the author to a tool, and never publish an e-mail address they keep private.
- Never commit personal files, keys, certificates, passwords or build results.
- Do not rewrite or force-push shared history unless the owner asks for it.
- A push cancels checks that are still running on the same branch. Collect commits and push once, because a cancelled run saves nothing for the next one. A new trial build of the installers replaces the old one, but a build for a draft always finishes. `[skip ci]` is only for documents.

One job is one branch and one pull request, never one for each small task. Push once, at the end. Push directly to `main` only when the owner asks for it. Fill in the pull request template.

## From a change to a release

This is the owner's standing way of working. It needs no new question for each step, except those under [Ask the owner first](#ask-the-owner-first).

1. **Divide.** A job gets one `work/` branch and one git worktree for each agent so concurrent edits do not share a working copy or build state. One person or agent joins the parts, solves conflicts, and alone pushes, merges and tidies up.
2. **Check locally.** Run the complete checks once, when the whole job is finished, on the systems it touches where they are available. Say what was not run.
3. **Review.** Someone who did not write the change reviews the finished pull request once. High-risk parts get their own review. After a repair, review only what changed.
4. **Merge in batches.** A pull request needs **Pull request checks** on its exact commit and current `main`. It covers the title, rules, scripts, formatting, page tests and website on one Linux machine. It is not proof that the engine works. Merge with **Merge a designated owner PR**. Never go around a rule of `main`, even when an account could.
5. **Freeze and prove.** When everything for a version is on `main`, the full **ci** workflow and the installers run on that one commit. A failure is fixed through a new pull request. The new commit then starts again from the beginning.
6. **Publish** only when the owner has asked for that version, as [Versions](#versions) says. A request covers one version and never the next.
7. **Tidy up.** Close an issue with the evidence for it. Delete a branch only after checking that nothing in it is missing from `main`.

## Documents to keep true

| When you change | Update |
| --- | --- |
| Something people see or use | `CHANGELOG.md`, `docs/help.md`, and the README if it is a main feature |
| What is supported, or a gap | `docs/limitations-reference.md` in full, and `docs/limitations.md` and `docs/formats.md` in plain words |
| A limit | `docs/limits-reference.md` with its source, and `docs/limits.md` in plain words |
| Structure or an engine | `docs/architecture.md` and the table above |
| Protection, permissions or parsing | `SECURITY.md` |
| Speed or memory | `docs/performance.md` and `docs/benchmarks.md`, with numbers you measured |
| Working notes, progress and release evidence | `.private/`, which Git ignores. Never `docs` or a commit. A gap that people notice also goes in `docs/limitations.md` |

Keep two kinds of readers apart. Everyday pages explain what a person sees and does, without code, file paths or developer terms. Technical details go to the technical pages. `docs/.vitepress/audience.mjs` lists both, and the site build checks the words.

Write short sentences in plain English. Mark partial things as partial. Never write a number, a test result or a supported system that you have not seen.

### Words to use

Every page tells one story. Use these texts exactly, so that adding a tool never makes another page false.

- **Headline:** One free app for everyday files
- **Description:** Edit PDFs, shrink photos, compare spreadsheets and trim videos in one free app for Windows, Mac and Linux.
- **The three promises:** the full form stands at the top of this file. It goes in the README, the home page, the privacy page and Settings. The short form is for lists, badges and footers: Works offline by default · Originals stay safe · Honest about limits. Keep the order.
- **Connection labels:** every tool has exactly one, taken from what its code does. Never invent a fourth.
  1. **On this computer:** needs no connection.
  2. **Connects when you ask:** connecting is part of its job. It says where before it connects.
  3. **Optional connection:** works without one. The extra stays off until you turn it on.

| Instead of | Write |
| --- | --- |
| “offline app”, “offline tools”, “local-only app” | “one free app for everyday files” |
| “100% offline”, an “Offline” badge on a tool | One of the three connection labels |
| “never uploads”, “no file uploads”, “nothing leaves your computer” | “Your files stay on your computer unless you choose to send them.” |
| A fixed count or a full list of tools in a headline | A few example tasks and a link to all tools |
| “except Browser”, “apart from API Studio” in general text | “Tools that connect say so before they do.” |
| “secure”, “private” or “safe” as praise | The fact behind it |

Keep “offline” where it is an exact fact a person needs: set-up without internet, language packs, printer status and warnings about cached files. Describe only what the public download contains. While `packaging/browser.json` says `off`, do not offer Browser as a feature, and keep the upgrade notes about it. Do not promise a tool that is not released.

### When you add a tool

1. Give the new tool one connection label.
2. Add it to the catalogue and, if it connects, one row to the privacy table.
3. State its limits in `docs/limitations.md`.
4. Leave the headline and the promises as they are.

The catalogue is `apps/desktop/src/lib/tools.ts` for the app and `docs/.vitepress/theme/catalog.js` for the website. The privacy table is the first table of `docs/privacy.md`.

## Versions

1. Set the same version in `Cargo.toml` and `apps/desktop/package.json`. Update `CHANGELOG.md` and the links in `docs/release-notes.md`.
2. Use a trial run of **release** (`draft` and `publish` off) for pre-freeze or branch packaging checks. On a frozen release commit on `main`, a single run with **draft** turned on already builds, installs, signs and tests every installer (including Intel Mac) and leaves the release private only if every platform passes — no duplicate Intel trial on the identical frozen commit is needed.
3. **Only the owner decides to publish**, by asking for a run on `main` with only **publish** turned on for that version and the five values from the summary of the accepted draft run. That run builds nothing. The script `publish` makes the accepted draft public only when all tests passed on the same commit, `main` still stands there and every file is the one that was accepted. Never turn it on without being asked for that version. Never push a version tag: a version whose tag exists already is refused.
   Push nothing to `main` until the version is public. If `main` moved, the draft can't be published this way. Make a new one for the new commit.
4. Never replace the files of a published version. Fix the problem and publish a new one.
5. Installer names stay the same in every version, because the download links in the README depend on them.
6. **One download for each system.** The README, the website and the release page offer one file for Windows (`QuireHut-windows-x64-setup.exe`), one for Linux (`QuireHut-linux-x64.AppImage`) and one for each kind of Mac. They do not name the smaller Windows installer, the `.deb` or the setup archive. Those stay in the release, because installed copies update with them. The release page describes only its own version. `scripts/rules.mjs` and the website build check this on every change.

## Ask the owner first

Publishing a version, spending money, creating accounts, certificates and signing, changing the licence, adding anything that uses the network, and changing a rule in `docs/specification-notes.md`.
