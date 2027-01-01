---
name: release
description: The complete checks, the way from a finished change to a merged pull request, and preparing or publishing a version. Use when a whole job is finished, a pull request leaves draft, or the owner asks for a release. Not for work in progress.
---

# Finish a job or a release

## Once, at the end of the whole job

Run this before the pull request leaves draft:

```sh
node scripts/check.mjs --all
```

It stops after the first group with an error. Its steps are rules, formats and notices, then lints and types, then the lints for other systems, the tests of the scripts, the page build, `scripts/test.sh` with every Rust and page test, and `node tests/ui/run.mjs` with every workflow. After a repair, repeat only the step that failed, and the complete set once at the end. The complete run makes as many random edits as **ci**. Only `--tests` makes fewer.

`scripts/platform-clippy.mjs` lints the whole workspace on this system and the five portable crates written only in Rust (`ff-core`, `ff-resize`, `ff-translate`, `ff-export`, `ff-jobs`) for `aarch64-apple-darwin`, `x86_64-apple-darwin` and `x86_64-pc-windows-msvc`. Install the missing targets with `rustup target add aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-msvc`; a missing target fails the check. It keeps its build in `target/platform-clippy` of this checkout, so another checkout cannot supply old results. `check.mjs` and CI pass `--other-systems`, because they have just read the whole workspace for this system. It does not replace the Clippy checks that CI runs natively on each system for crates with C or Objective-C code.

`node scripts/platforms.mjs` goes further where the tools are installed, and lists what this computer can do. `check.mjs --all` uses its `lint` for each system that is ready.

| System | `lint` | `test` | Needs |
| --- | --- | --- | --- |
| `windows` | Whole workspace | Compiled and linked, **not run** | cargo-xwin, LLVM, lld, nasm and the Windows SDK, whose licence a person accepts |
| `mac-intel` | Whole workspace | Runs through Rosetta | A Mac with Apple silicon |
| `linux` | Whole workspace | Runs in Docker on this processor, with the packages of **ci** | Docker |
| `linux-amd64` | The same, much slower on another processor | The same | Docker |

For a change to code of one system, a library or the build, also run `node scripts/platforms.mjs test --changed`. `installer linux` builds a trial package. A result is kept in `target` and counts only for exactly the same files and compiler; `--again` repeats it.

These builds take many gigabytes. `node scripts/caches.mjs` shows how many and what is out of date. `clean` lists what would go, and only `clean --yes` deletes it. `clean --all` also takes the builds for other systems that are in use, so the next check compiles them again. Show the person the list and wait for a yes. It never touches the builds of another checkout.

Report what you ran and what happened. If something failed or was not run, say so. A filtered run is no evidence for a release. Say what was only compiled and what really ran. Only the **ci** and **release** workflows prove Windows, an Intel processor and the real installers.

## From a change to a release

This is the owner's standing way of working. It needs no new question for each step, except those under "Ask the owner first" in [AGENTS.md](../../../AGENTS.md).

1. **Divide.** A job gets one `work/` branch. Several agents share it only when their parts change different files. One person or agent joins the parts, the generated bindings and the documents, compares every claim with the change itself, solves conflicts, and alone pushes, merges and tidies up.
2. **Check locally.** Run the complete checks once, when the whole job is finished, on the systems it touches where they are available. Say what was not run.
3. **Review.** Someone who did not write the change reviews the finished pull request once. High-risk parts get their own review. After a repair, review only what changed.
4. **Merge in batches.** A pull request needs **Pull request checks** on its exact commit and current `main`. It covers the title, rules, scripts, formatting, page tests and website on one Linux machine. It is not proof that the engine works. Merge with **Merge a designated owner PR**. Never go around a rule of `main`, even when an account could.
5. **Freeze and prove.** When everything for a version is on `main`, the full **ci** workflow and the installers run on that one commit. A failure is fixed through a new pull request. The new commit then starts again from the beginning.
6. **Publish** only when the owner has asked for that version, as "Versions" below says. A request covers one version and never the next.
7. **Tidy up.** Close an issue with the evidence for it. Delete a branch only after checking that nothing in it is missing from `main`.

## Versions

1. Set the same version in `Cargo.toml` and `apps/desktop/package.json`. Update `CHANGELOG.md` and the links in `docs/release-notes.md`. The README names no version: it describes the newest one, and advice for an older one goes in `docs/help.md`.
2. Use a trial run of **release** (`draft` and `publish` off) for pre-freeze or branch packaging checks. On a frozen release commit on `main`, a single run with **draft** turned on already builds, installs, signs and tests every installer (including Intel Mac) and leaves the release private only if every platform passes — no duplicate Intel trial on the identical frozen commit is needed.
3. **Only the owner decides to publish**, by asking for a run on `main` with only **publish** turned on for that version and the five values from the summary of the accepted draft run. That run builds nothing. The script `publish` makes the accepted draft public only when all tests passed on the same commit, `main` still stands there and every file is the one that was accepted. Never turn it on without being asked for that version. Never push a version tag: a version whose tag exists already is refused.
   Push nothing to `main` until the version is public. If `main` moved, the draft can't be published this way. Make a new one for the new commit.
4. Never replace the files of a published version. Fix the problem and publish a new one.
5. Installer names stay the same in every version, because the download links in the README depend on them.
6. **One download for each system.** The README, the website and the release page offer one file for Windows (`QuireHut-windows-x64-setup.exe`), one for Linux (`QuireHut-linux-x64.AppImage`) and one for each kind of Mac. They do not name the smaller Windows installer, the `.deb` or the setup archive. Those stay in the release, because installed copies update with them. The release page describes only its own version. `scripts/rules.mjs` and the website build check this on every change.
