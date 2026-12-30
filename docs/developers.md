# Developer tools and contributions {#contribute-to-quirehut}

## Use Developer Tools

Open [Developer Tools](developer-tools.md) to find nine built-in desktop utilities. Start with [JSON Studio](developer-tools.md#json-studio) to explore data and generate models, [compare settings and logs](developer-tools.md#logs-env-compare) or [inspect browser traffic](developer-tools.md#har-jwt-inspector).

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

### Refreshing website release metadata

When a new public release is published on GitHub, refresh the download snapshot from the release assets or GitHub release JSON, then rebuild and verify the site:

```sh
gh release view vX.Y.Z --json tagName,publishedAt,assets | node scripts/release-meta.mjs --gh-json -
cd docs && npm run build
```

The published website does this by itself for the latest public release. The copy in the repository serves local builds and pull requests. `docs/.vitepress/release-assets.json` keeps the displayed version, installer sizes, Windows single- vs two-installer options, structured data and verification checks aligned in one place. Nothing else has to change for a new version. For a feature on `main` that is not published yet, set `minVersion` in `docs/.vitepress/theme/catalog.js` and add `<AvailabilityNotice min="X.Y.Z" />` to its guide. Both notices disappear once that version is out. The site build refuses text that says by hand which version is current or still to come.

After a change to the look or the search, run `npm run test:browser` in `docs`. It opens every page in phone, tablet and desktop sizes, in dark mode and at 200% zoom, and goes through the search, the downloads and the menus. It uses the Playwright of `tests/ui` and names each browser that is not installed.

## Test and submit

Add a regression test for changes in behaviour. Use `scripts/test.sh` or `scripts\test.cmd` for the application suite. Include the steps you tried, expected and actual results, operating system and anything unverified in your pull request. Open it from your fork against **main**. Only the maintainer can push directly.

### GitHub checks

Every pull request needs **Pull request checks**. They start when it is opened, updated or renamed, and take a few minutes on one Linux machine. A draft gets none. Its checks start when you choose **Ready for review**, and it can’t be merged before they pass. They cover the title, the repository rules, the scripts of CI and releases, formatting, the page tests and this website. They do not build the engine or test macOS and Windows, so run the tests for your change yourself.

The full **ci** workflow is for a release. It runs on the frozen commit of `main`, and its **CI result** is what publication asks for. The label `ci:run` can still start it on one ready pull request. Use it only when the owner asks for it. On a pull request it runs the checks that the change needs. The scope job compares the merge commit with its base. Writing and website changes build and check the site. Documents used by Rust tests also select their readers. Page tests run on all three systems. A page change also runs complete browser workflows on Linux. Changes confined to the Mac installer checks, OCR checks or measurement script run Mac checks. Shared contracts, workflow changes, security policy edits, deletions and uncertain changes run all checks.

Cargo metadata supplies the package graph, including development and platform dependencies. The selector adds programs started by tests and files read across packages, then follows reverse dependencies. The normal program build stays separate from test compilation so test features cannot hide a missing dependency. Nextest runs selected tests in parallel. Binding exports share a serial group, timing-sensitive tests run alone, and Cargo runs documentation tests separately.

The lint jobs for Linux and Windows start together with the test jobs, as soon as the quick checks of the run have passed. No test job waits for a lint, and **CI result** waits for every one of them, so a lint that fails still fails the run. The Linux lint job reads the whole workspace once for Linux. It then reads the five portable crates for both kinds of Mac and for Windows. On Linux the complete workflows in a browser run in a job of their own, **browser (ubuntu-24.04)**, beside the Linux test job, so the two do not share one machine. **CI result** needs that job wherever the workflows are selected.

Manual full runs on `main` save shared compiled dependencies. No other run saves them. A pull request only reads what `main` holds. The lints and tests of a system read the same entry, and the tests save it. The browser job reads the Linux entry too. After a change to the workspace settings a run starts from the last entry and compiles only what differs. CI links with mold on Linux and LLD on Windows. Installers keep the usual linkers. On Linux, CI replaces a package mirror that is slow or does not answer, and `main` stores the downloaded packages. CI moves workspace packages out of the build directory before compiling, should an entry hold any. The Mac lints run in the Mac test job, so that CI needs one Mac. Mac and Windows install the programs that only tests use in the background while Cargo builds. The job waits for them before the first test. The Mac tests use the page that was built and tested first, after comparing its digest. Windows builds its own. After a manual run on `main`, a small job deletes the entries that a newer one replaced. It decides nothing about the result. Small nextest archives are checked against pinned digests. The summaries show queue and execution times separately, every step of ten seconds or more, the caches each job found, how many entries the branch and `main` hold and the number of dependencies actually compiled. A cache hit alone does not prove a build was warm. Each test job keeps Cargo's report of how long every crate took to compile as `build-timings-…` for 7 days. When a run fails, **CI result** names the first failure, its job and step with a link to the log, and what to do next. That summary decides nothing. The step before it has the verdict.

A manual **ci** run on `main` has an option **reuse**. It is off unless you turn it on, and it is for the time between a failed full run and the release. With it, a heavy check keeps the result of the newest earlier manual run on `main` when three things hold: that run was started by the owner or by the release workflow for a commit that the current one contains; a machine ran the check there to success, at most 7 days ago; and the files changed since then cannot reach the check. The scope job decides the last point with the same selection as for a pull request. A check that failed, was stopped or never started always runs again. A change to a workflow, a CI script, the compiler, a dependency, a build script, `packaging` or `scripts`, a deleted file, more than 40 files and anything unclear run every check. After a change to the page alone, the Mac and Windows tests are kept and the tests of the page run there instead. Every Rust crate currently holds or depends on code that differs between systems, so a fix in Rust code runs everything again. What is kept in practice are fixes of documents, of the page, of its tests and browser workflows, and of the Mac checks. The title of such a run ends with `with reused results`. Its summary lists what ran, what was kept with a link to the earlier job, why the rest was not kept, and the estimated machine time saved. **CI result** reads every kept result again before it turns green. A release never uses such a run: the release workflow starts or accepts only a full run, and publication refuses any other.

Merging does not start the desktop suite. Pages deploys site changes from `main`. For a release, the full **ci** workflow must pass on the exact frozen commit. See the release process below.

The quick pull request workflow and the full workflow use the same title check as the owner merge helper. A title failure stops the full workflow in `scope`. Correct the title and let the quick checks run again. A refusal at this step does not use up a validation attempt for that commit. The merge helper rejects a title changed during review and filters the squash body with the commit hook’s trailer rule. See [Pause automation](https://github.com/golam-sorwar/QuireHut/blob/main/docs/signing.md#pause-automation) for the repository switch.

**Recover interrupted CI** covers validation runs and owner-triggered installer trials on current main or work branches. The recovery summary distinguishes a cancellation while waiting for a runner (`cancelled_queued`) from one after runner assignment or the start of a step (`cancelled_running`). Neither label alone authorises a retry. A hosted Mac job can time out in the queue before GitHub assigns a machine. In that case no test has run. Recovery checks for an empty step list, no assigned runner and a single confirmed acquisition failure. Conflicting failures stop recovery. The first retry waits about 30 seconds and the next about two minutes. Mac test jobs move from `macos-15` to `macos-26` on retry. Installers keep their original runner type. Other eligible interruptions wait about two and five minutes. One of them is a download that Windows refused because the server that lists withdrawn certificates did not answer (`CRYPT_E_REVOCATION_OFFLINE`). Any other certificate error stays final. Installer trials have a third retry after about ten minutes. Before each retry it rechecks the commit and GitHub's evidence. Returning a pull request to draft stops recovery. A newer run blocks recovery unless its jobs prove that it only preserved a previous result for the same pull request, head and base. A skipped scope alone is insufficient. When several test or lint jobs fail to acquire runners together, CI can retry the failed set only if GitHub confirms every cancellation and the only other failure is the aggregate check. Unknown cancellations, stale changes, test failures and publication are excluded. A **ci** run that **Prepare and Publish Release** started is left to that workflow, which repeats it itself.

The owner may designate one owner-authored pull request from a same-repository `work/` branch in **Actions → Merge a designated owner PR** on `main`. Supply its number and full head commit. The workflow waits for any required approvals and successful **Pull request checks** on that exact head and current `main`, then requests a squash merge. The merged commit keeps the messages of the pull request without lines that tools add. A skipped, pending or missing check stops the merge. While a release draft or publication is active, the merge waits unless the owner records an emergency reason. That override never skips CI or security checks. The download-page update of a live release may merge its own metadata pull request while that same release run is still going. A new commit needs a new dispatch. Required human reviews still apply.

[Contribution rules](https://github.com/golam-sorwar/QuireHut/blob/main/CONTRIBUTING.md) · [Code of conduct](https://github.com/golam-sorwar/QuireHut/blob/main/CODE_OF_CONDUCT.md) · [Engineering constraints](https://github.com/golam-sorwar/QuireHut/blob/main/docs/specification-notes.md) · [Release process](https://github.com/golam-sorwar/QuireHut/blob/main/docs/signing.md)
