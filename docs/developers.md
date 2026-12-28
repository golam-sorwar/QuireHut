# Developer tools and contributions {#contribute-to-quirehut}

## Use Developer Tools

Open [Developer Tools](developer-tools.md) to find the same eight sections as in the desktop app. Start with [JSON Studio](developer-tools.md#json-studio) to explore data and generate models, [compare settings and logs](developer-tools.md#logs-env-compare) or [inspect browser traffic](developer-tools.md#har-jwt-inspector).

To [test emails locally](developer-tools.md#test-emails-locally), start **Email Sandbox** and keep QuireHut running. The [command line](cli.md#inspect-local-test-email) can connect to that sandbox or start a separate temporary one without the desktop app.

## Explore the source

Browse the [repository](https://github.com/golam-sorwar/QuireHut), [licence](https://github.com/golam-sorwar/QuireHut/blob/main/LICENSE) and [security policy](https://github.com/golam-sorwar/QuireHut/blob/main/SECURITY.md). [Report a bug or suggest a feature](https://github.com/golam-sorwar/QuireHut/issues/new/choose) with your version and a made-up example.

QuireHut uses Rust for its engines, Tauri for desktop integration and Vue for the interface. Read the [architecture overview](architecture.md) to trace a file from the window to the worker.

## Choose a first contribution

Try a guide with a made-up file, reproduce an [open issue](https://github.com/golam-sorwar/QuireHut/issues) or improve an error message. Discuss large changes before starting. Use [private reporting](https://github.com/golam-sorwar/QuireHut/security/advisories/new) for security issues.

## Run locally

Install the [platform prerequisites](https://github.com/golam-sorwar/QuireHut/blob/main/CONTRIBUTING.md#set-up). Fork the repository, then replace YOUR-LOGIN with your GitHub username.

```sh
git clone https://github.com/YOUR-LOGIN/QuireHut.git
cd QuireHut
git switch -c improve-guide
node scripts/setup.mjs
pnpm --dir apps/desktop install --frozen-lockfile
scripts/dev.sh
```

On Windows use `scripts\dev.cmd`. For documentation-only changes, you can skip the desktop setup and use the site commands below.

## Preview the documentation

From the repository root, use Node.js and npm to build the guides separately from the desktop app.

```sh
cd docs
npm ci --ignore-scripts
npm run build
npm run preview
```

Follow the printed local URL. Run `npm run dev` for live editing. Keep screenshots synthetic and check both themes at a narrow width. Commit the Markdown and relevant source files. Generated output stays local.

## Test and submit

Add a regression test for changes in behaviour. Use `scripts/test.sh` or `scripts\test.cmd` for the application suite. Include the steps you tried, expected and actual results, operating system and anything unverified in your pull request. Open it from your fork against **main**. Only the maintainer can push directly.

### GitHub checks

Every pull request needs **CI result**. That check runs only after the label `ci:run` is applied to a ready pull request. Opening, updating or reopening a pull request does not start it, and a draft never runs it. The label is removed as soon as it is applied, so a later commit can request CI again even if the expensive run is still waiting. Other labels do not produce a skipped **CI result**. If the same commit already passed, adding another label keeps that green result. If it has not passed, **CI result** fails. The scope job compares the merge commit with its base. Writing and website changes build and check the site. Documents used by Rust tests also select their readers. Page tests run on all three systems. A page change also runs complete browser workflows on Linux. Changes confined to the Mac installer checks, OCR checks or measurement script run Mac checks. Shared contracts, workflow changes, security policy edits, deletions and uncertain changes run all checks.

Cargo metadata supplies the package graph, including development and platform dependencies. The selector adds programs started by tests and files read across packages, then follows reverse dependencies. The normal program build stays separate from test compilation so test features cannot hide a missing dependency. Nextest runs selected tests in parallel. Binding exports share a serial group, timing-sensitive tests run alone, and Cargo runs documentation tests separately.

Manual full runs on `main` save shared compiled dependencies. No other run saves them. A pull request only reads what `main` holds. The lints and tests of a system read the same entry, and the tests save it. After a change to the workspace settings a run starts from the last entry and compiles only what differs. CI links with mold on Linux and LLD on Windows. Installers keep the usual linkers. On Linux, CI replaces a package mirror that is slow or does not answer, and `main` stores the downloaded packages. CI moves workspace packages out of the build directory before compiling, should an entry hold any. The Mac lints run in the Mac test job, so that CI needs one Mac. Mac and Windows install the programs that only tests use in the background while Cargo builds. The job waits for them before the first test. The Mac tests use the page that was built and tested first, after comparing its digest. Windows builds its own. After a manual run on `main`, a small job deletes the entries that a newer one replaced. It decides nothing about the result. Small nextest archives are checked against pinned digests. The summaries show queue and execution times separately, every step of ten seconds or more, the caches each job found, how many entries the branch and `main` hold and the number of dependencies actually compiled. A cache hit alone does not prove a build was warm.

Merging does not repeat the desktop suite. Pages deploys site changes from `main`. For a release, the full **ci** workflow must pass on the exact frozen commit. See the release process below.

**Recover interrupted CI** covers validation runs and owner-triggered installer trials on current main or work branches. It can rerun an interrupted job and its dependants after about 2, 5 and 10 minutes. It rechecks GitHub's evidence and the current commit before each retry. When several test or lint jobs fail to acquire runners together, CI can retry the failed set only if GitHub confirms every cancellation and the only other failure is the aggregate check. Unknown cancellations, stale changes, test failures and publication are excluded.

The owner may designate one owner-authored pull request from a same-repository `work/` branch in **Actions → Merge a designated owner PR** on `main`. Supply its number and full head commit. The workflow waits for any required approvals and a successful **CI result** on that exact head and current `main`, then requests a squash merge. A skipped, pending or missing check stops the merge. While a release draft or publication is active, the merge waits unless the owner records an emergency reason. That override never skips CI or security checks. The download-page update of a live release may merge its own metadata pull request while that same release run is still going. A new commit needs a new dispatch. Required human reviews still apply.

[Contribution rules](https://github.com/golam-sorwar/QuireHut/blob/main/CONTRIBUTING.md) · [Code of conduct](https://github.com/golam-sorwar/QuireHut/blob/main/CODE_OF_CONDUCT.md) · [Engineering constraints](https://github.com/golam-sorwar/QuireHut/blob/main/docs/specification-notes.md) · [Release process](https://github.com/golam-sorwar/QuireHut/blob/main/docs/signing.md)
