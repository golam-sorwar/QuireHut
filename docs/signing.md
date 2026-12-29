# Signing the installers

This page is for maintainers preparing releases. If you are downloading QuireHut and see a warning from your computer, read the [download safety guide](download-safety.md) instead.

Operating system publisher checks are separate from Tauri updater signatures.

## Pause automation

Set the repository Actions variable `QUIREHUT_AUTOMATION_PAUSED` to `true` to block new owner merges, automatic recovery and release work. Only an unset or empty value or the exact value `false` lets these jobs proceed. The switch grants no permissions. Only the owner can authorise publication.

GitHub reads the variable when it queues a workflow. To stop work already in progress, open **Actions**, select the relevant workflow and choose **Disable workflow** from its menu. Cancel queued and running jobs too. A write that has already started can still finish.

- Disable `owner-merge.yml` to stop a pending merge, including one with a release freeze override.
- Disable `recover.yml` to stop automatic retries. Recovery also checks that the workflow it would retry is enabled. The release workflow repeats only a CI run that it started itself; disable `prepare-release.yml` or `ci.yml` to stop that too.
- Disable both `prepare-release.yml` and `release.yml` to stop preparation, draft creation, publication and download page updates. A manual release uses `release.yml` directly.

These checks read the current workflow state before the relevant writes. If GitHub cannot confirm the expected workflow is active, the write stops. The controller can still cancel a failed build. Ordinary pull request checks are independent.

Before resuming, inspect the frozen commit, active runs, draft, public release and tag. If a publication request may have reached GitHub, verify its outcome before taking any further action. Re-enable only the workflows you disabled and clear the pause variable when it is safe to resume.

## Prepare and Publish Release

On `main`, check the version in the manifests, changelog and release notes. Complete the [installer checklist](#installer-checklist) or record the outstanding manual risks before authorising publication. In **Actions → Prepare and Publish Release → Run workflow**, select `main` and enter the version without a leading `v`. Leave publication off for a verified private draft. Select publication only to authorise making that exact version public after verification.

The workflow checks the owner and frozen commit and requests one private draft including Intel Mac. It checks all installer jobs, files, release notes, checksums and signed update entries. It can recover a confirmed infrastructure interruption before a draft write. With authorisation it promotes the verified draft without rebuilding and downloads the public files again. A later owner dispatch can promote an existing verified private draft while the original artifacts are available. If a promotion was attempted, inspect its outcome before using the manual procedure. Publication is never retried automatically.

CI and the installers run at the same time:

- The workflow uses a manual **ci** run that exists for the commit, also while it is still running. Otherwise it starts one. A finished run is judged first.
- A release never accepts a **ci** run that kept earlier results, which its title shows by ending with `with reused results`: the workflow stops before it builds anything when such a run is the newest one for the commit, publication refuses it, and the owner starts a full **ci** run on `main` first.
- No draft is written before that run is green. The job `wait-for-ci` waits for it, at most four hours, and the job `draft` looks once more directly before it writes.
- A real failure in **ci** stops the installers. A real failure of an installer leaves **ci** running, so that the next start for the same commit can use it.
- If `main` moves, the workflow stops the installers and a **ci** run that it started itself. It never stops one that the owner started by hand.
- A cancelled **ci** run is not repeated. Start **ci** by hand before the next release of the same commit.
- GitHub sends no completion event for a **ci** run that the workflow started itself, so **Recover interrupted CI** never sees it. After a confirmed interruption the workflow repeats such a run itself, at most twice and under the same checks. **Recover interrupted CI** leaves every attempt of such a run alone. A run that the owner started stays with **Recover interrupted CI**.
- After a lost connection it reads from GitHub again, up to three times in all. It never repeats a start or a publication.
- GitHub may name a new run before it can show it. The workflow then reads that same run again, for up to one minute. A run that stays missing, and any other missing run, ends the release.

The Linux and Windows installers are built in one job and tried in another, `try-linux` and `try-windows`, on a fresh machine and with exactly the files that were built. A Mac builds and tries in one job. If only the try failed in a trial run, choose **Re-run failed jobs**. Nothing is built again. `scripts/publish.sh` lists the required jobs, 8 of **ci** and 10 of **release**. A test compares the lists with the workflows.

The installer checks on disposable runners use checksum-pinned earlier releases. They open synthetic documents in 1.0.0, install the candidate and check the settings and file history again. They also check the candidate with a separate legacy profile. These checks do not establish that a live update works on every user device.

Before the first automated release, set up the download metadata PR once.

1. In **Settings → Environments**, create `release-metadata`. Under **Deployment branches and tags**, select **Selected branches and tags** and allow only the branch `main`.
2. Create a fine-grained personal access token for the repository owner. Limit access to QuireHut. Grant **Actions** read access and **Contents** and **Pull requests** read and write access. Keep the existing review rules. When code-owner review is required, a second eligible code owner must review the PR. Its author cannot approve it.
3. Save the token as the environment secret `RELEASE_PR_TOKEN` in `release-metadata`. Keep it out of repository and organisation secrets. The website job needs this credential to open the PR under the owner’s identity.

Every run ends with the job `report`. Its first lines say that the version is public, with a link, or that it is not. After a failure they name the first failure, the affected job with a link and the next action. The controller writes the same verdict at the top of its own summary and reads the release once more for it, also after a failure. The job `report` holds no permission. It uses what the controller found and looks once at the public address of the checksum list, so it also answers after a cancelled run. A run can be marked as failed although its version is public, for example when the owner published by hand afterwards. The report then says that the version is public. A promotion in **release** ends with the same statement.

Publication and the website have separate results in the report. Without the token, the website step stops before writing a branch. The metadata PR changes the README sizes and the download index, follows the normal checks and independent approval rules and waits for Pages. After a timeout, use **Re-run failed jobs** on the original release run. If the metadata PR is already merged and its commit is still at the tip of `main`, the website job verifies the files and Pages without writing anything. A later unrelated commit stops this check.

## Trial builds and releases

In **Actions → release → Run workflow**, leave all options off for a trial on Linux, Windows and Apple silicon. Select **Include Intel Mac in a trial** to test all four targets on a branch or before freezing `main`. On a frozen release commit on `main`, a single run with **Create a private draft only** checked builds, signs, and runs every installer test on all four targets (including Intel Mac) and creates the private draft only if every platform passes — so a separate Intel trial on the identical frozen commit is unnecessary.

To publish, never turn on the draft option and the promotion option in the same run. After reviewing and accepting the private draft, open **Actions → release → Run workflow** on **main**, check **Promote an accepted draft run without rebuilding**, and enter all five values printed in the draft run summary: `promote_run_id`, `promote_run_attempt`, `promote_sha`, `promote_draft_id`, and `promote_manifest_sha256`. Promotion never rebuilds, re-signs, creates a draft, or replaces files. It downloads the exact `installer-*` artifacts from that draft run within the 7-day retention window, verifies the updater signatures, reconstructs `latest.json` and `SHA256SUMS.txt`, asserts the digest matches `promote_manifest_sha256`, and promotes the draft only if `main` has not moved, the version tag does not exist yet and all required jobs passed. It compares the checksum of every file in the draft just before and just after publishing. A draft run and a promotion never write to a release at the same time.

Use a new version with matching release notes. A draft that the owner starts directly with **release** doesn’t wait for **ci**. Before promoting it, open **Actions → ci → Run workflow**, select `main` and start the full suite. Publication requires a successful manual run on the exact release commit, including every platform job. If `main` changes, review the stale private draft and resolve it before creating a new draft on a freshly verified commit. Existing releases are never overwritten. The workflow rejects an already published version before building or promoting. If CI is still running, promotion waits up to 30 minutes and checks that `main` has not moved before making the draft public. If the wait expires, re-run the failed publish job once CI passes. The draft stays private until all checks pass.

### Continue after a Mac runner was unavailable

1. Open the failed job in **Actions**. Confirm that GitHub could not assign a Mac and that no test, signing or checksum check failed. Keep `main` on the same commit. Let any active recovery finish before acting.
2. If **ci** was interrupted, choose **Re-run failed jobs** on the full manual run for that commit. Wait for all required jobs and **CI result** to pass. If there is no such run, start **ci** manually on `main` first.
3. For an owner-started **release** draft that never reached the draft write, choose **Re-run failed jobs** on that draft run. A draft started by **Prepare and Publish Release** needs its original controller to stay active. If the controller has stopped, inspect the release and tag first. Only if neither exists and no release run is active, start a manual draft on the unchanged commit. If a private draft already exists, locate its successful run and review it before proceeding.
4. Open **Draft ready for review** in the successful draft summary. Copy all five promotion values together. Use that summary’s `promote_run_attempt` even if it is now `2` or higher. The CI and controller attempts are separate. Stop if a value is missing, the artifacts expired or the commit changed.
5. After accepting the draft, follow the manual promotion procedure above with only **Promote an accepted draft run without rebuilding** selected. If a promotion was already attempted, check its outcome, the tag and the release before any further action. Never retry a promotion automatically.

## Installer checklist

Go through this for the files of the accepted draft, before they become public. **Automatic** means that every trial build and every draft does it on a throw-away machine and stops at the first mistake (`scripts/try-package.mjs`, `scripts/test-offline.mjs`, `scripts/test-linux-setup.py`). **Person** means that only someone at a real computer can answer it. Use made-up files. Record the version, the system, the file and its checksum with each answer in `.private`. An empty line is an open risk, not a pass.

For an upgrade, first install the earlier version from its release page. Change the theme, pin a tool, open two PDFs and add a note in **My places**.

**Every system**

| Check | Automatic | Person |
| --- | --- | --- |
| The file matches `SHA256SUMS.txt` | Yes, for the draft and again for the public files | Once, with the command from the [install guide](start.md#check-the-download) |
| New install on a computer that never had QuireHut | No. The machines install 0.4.0 first | **Yes** |
| Upgrade from 1.0.1: settings, pinned tools and file history stay | No. Upgrades from 0.4.0 through 1.0.0 are tried | **Yes** |
| Upgrade from 1.1.0: the same, and My places works afterwards | No | **Yes** |
| Upgrade from 1.1.0 through **Settings → Updates** | No. Only the signatures and the update list are checked | **Yes**, after publication, as the app reads the public list |
| The command line, a PDF, a picture, text recognition, sound and video work after installing | Yes | No |
| Start without any network: turn off Wi-Fi and unplug the cable, restart the computer and open QuireHut, a PDF and one of the Developer Tools | In part. The installed command line and the page run with outside connections blocked. The window does not | **Yes** |
| The words, icons and sizes of the installer look right, in light and dark | No | **Yes** |
| Removing QuireHut keeps the person’s documents | No | **Yes** |

**Windows 10 and 11**

| Check | Automatic | Person |
| --- | --- | --- |
| Both installers put the same programs on the computer | Yes | No |
| **Standard** over an earlier version, on a computer with WebView2 | Yes, silently, over 1.0.0 | **Yes**, by hand over 1.0.1 and 1.1.0 |
| **Standard** without WebView2: it names the full installer and changes nothing, on a new computer and over 1.1.0 | No. The machines have WebView2. Only the text of the script is checked | **Yes**, on a virtual machine without WebView2 |
| **Full offline** without WebView2 and without a network | No | **Yes** |
| SmartScreen shows the steps that the [download safety guide](download-safety.md#open-on-windows-smartscreen) describes | No | **Yes** |
| Start menu entry, **Open with** and a second file while QuireHut is open | The registered file types and the second file | **Yes**, from Explorer |

**macOS, once with Apple silicon and once with Intel**

| Check | Automatic | Person |
| --- | --- | --- |
| Terminal installer, a changed download, a downgrade and the signature of the app | Yes | No |
| Drag the app from the disk image into **Applications**, also over 1.0.1 and 1.1.0 | Copied by a program | **Yes**, in Finder |
| Gatekeeper shows the steps that the [download safety guide](download-safety.md#open-on-macos-sequoia-and-tahoe) describes | No | **Yes** |
| Folder, screen and microphone access after an upgrade: macOS may ask again, and refusing is respected | No | **Yes** |
| Open on macOS 12, the oldest supported version | No | **Yes** |

**Linux, on Ubuntu 24.04 and one other distribution**

| Check | Automatic | Person |
| --- | --- | --- |
| Debian package over an earlier version | Yes, over 0.4.0 and 1.0.0 | **Yes**, over 1.0.1 and 1.1.0 |
| AppImage opens a file | Yes, unpacked, on a virtual screen | **Yes**, on a real desktop, by a double-click |
| Graphical setup installs and registers file types | Yes, on a virtual screen | **Yes**, on a real desktop, also over an earlier setup |
| Menu entry, icon and **Open with** | The launcher file only | **Yes** |

## Installer build tools

The Mac release jobs use installed tools when available and build missing NASM or pkgconf from checksum-verified sources in the runner’s temporary directory. They require no Homebrew installation.

The workflow saves the pinned engines separately before compiling the app. The cache keys separate the platforms. A change to an engine or its build steps requires another build. Messages and comments in `scripts/ffmpeg.mjs` are not build steps. See [how to prepare the caches](#prepare-the-caches-after-a-merge).

The output of the engine compilers goes to `vendor/logs`, so that warnings of QuireHut’s own code stay visible. If an engine fails to build, the last 200 lines appear in the job and the whole log is kept as `engine-log-…` for 7 days. The compilers start without the environment variables that are named like a key, password, token or proxy, so that none ends up in the log. `scripts/build-log.mjs` does not change what is built and is not part of a cache key.

## Prepare the caches after a merge

A release is faster when `main` already holds the compiled libraries and engines. A run on a branch cannot store them for `main`. So after a merge that changes an engine, the compiler or a library, the owner starts these on `main`, one after the other, and pushes nothing in between:

1. Start **ci** by hand and wait until it has ended. It stores the compiled libraries of the tests and lints, and the media engines for Linux and Mac with Apple silicon. The libraries are stored once they are built, also when a test fails afterwards. The table **Caches** in the summary may show other engines as missing. That is no error, as step 2 stores them.
2. Start **release** with only **Include Intel Mac in a trial** turned on. The run is called *Try installers*. It stores the compiled libraries of all four installers, the media engines for Windows and Intel Mac, the text recognition engines, the language and model files and the build tools for Mac. Wait until it has ended.
3. Start **Prepare and Publish Release**. It uses the green **ci** run from step 1 and finds the stored files.

Only one of these runs at a time. Step 2 then finds what step 1 stored instead of building it again, and the runs don’t wait for the same Mac machines.

The summary of each build shows **Cache hits**. In step 3 each of them should say `true`. A build that finds nothing still works. It only takes longer. Our own code is compiled and every check runs in any case.

Do all three within 7 days, because GitHub removes entries that nobody used for that long. Above 10 GB it removes those that were not used for longest. A full **ci** run on `main` therefore reads the engines once. Small jobs of **ci** and **release** delete the compiled libraries that a newer entry replaced. Entries of earlier engines stay until GitHub removes them. No result and no release waits for `caches-build`, `caches-windows` and `caches-intel`.

## Tauri updater signatures

Updater verification is free and independent of operating system certificates. The release workflow reads the existing Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Only the public key belongs in `tauri.conf.json`.

Before drafting a release, add a `## New in X.Y.Z` section to `docs/release-notes.md` matching the desktop package version. The workflow signs and verifies both Mac archives, both Windows setup executables, AppImage and Debian package. `scripts/updates.mjs` builds `latest.json` from these assets and their signatures. A release has exactly 18 files: seven installers, two Mac update archives, six signatures, the source archive of the media engine, `latest.json` and `SHA256SUMS.txt`. Any other list is refused. Check the draft contains the manifest and all six matching packages before you promote the draft. Promotion creates the `vX.Y.Z` tag.

After publishing a release, refresh `docs/.vitepress/release-assets.json` with `node scripts/release-meta.mjs --dir <folder> --version X.Y.Z --published YYYY-MM-DD` (or `--gh-json <file>`) so download sizes and dates on the website match the published files without runtime API calls. Update the version and approximate sizes in the README download table at the same time. The website lists the Standard installer for Windows only once this file has it, so there is no link to a file that is not public yet.

## macOS

### Optional local signing identity

Without an identity the release uses ad hoc signing. A stable identity may help the Mac recognise an update. The first launch warning remains. No one installing the app should add a certificate to their Mac or disable protection. See [Apple’s explanation of code identity](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements).

Only the owner prepares the certificate. Keep all private material outside the checkout.

1. In Keychain Access, choose Certificate Assistant → Create a Certificate. Use a unique name, Self Signed Root and Code Signing. Override the defaults to choose a long validity appropriate for the backup policy. Export the identity with its private key to a password-protected PKCS #12 file. Keep an encrypted backup.
2. Export the public certificate in DER form. Use `shasum -a 256` on this file. Put only its 64 hexadecimal digits in `packaging/mac-identity.sha256`. Review the fingerprint change before the first release.
3. In repository Actions secrets, set `QH_MAC_P12` to the base64 encoding of the PKCS #12 file and `QH_MAC_PASSWORD` to its export password. Use one signing method at a time. Never paste either value into a log or an issue.
4. Test both Mac installers in a trial on `main`. Only hosted Mac builds on that branch use this key. Each job imports it into a temporary keychain, checks the certificate before and after signing and removes the keychain. A missing key with a configured fingerprint, a changed pin since the last version tag or a mismatch stops the build. A lost key requires a reviewed migration.
5. State in the release notes that macOS may ask again. Test an upgrade between two signed versions with the same identity and check access on the supported Mac versions before claiming retention. macOS controls that choice.

### Developer ID and notarisation

Apple charges a yearly fee for the [Apple Developer Program](https://developer.apple.com/programs/). A free Apple account can't do this.

1. Join the Apple Developer Program.
2. In *Certificates, Identifiers & Profiles*, create a **Developer ID Application** certificate and open it on a Mac.
3. In *Keychain Access*, export it with its private key as a `.p12` file with a password.
4. At [account.apple.com](https://account.apple.com), create an app-specific password.
5. On GitHub, open **Settings → Secrets and variables → Actions** and add:

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE` | The result of `base64 -i certificate.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | The password of the `.p12` file |
| `APPLE_ID` | The e-mail address of the Apple account |
| `APPLE_PASSWORD` | The app-specific password, not the normal one |
| `APPLE_TEAM_ID` | The Team ID under *Membership details* |

The next version is then signed, sent to Apple for checking, and tested with the same check a Mac makes before opening a download. Nothing else has to change. If a secret is missing, the build stops and says so.

## Windows

| Way | Cost | Note |
| --- | --- | --- |
| [SignPath Foundation](https://signpath.org/) | Free for open-source projects it accepts | Windows shows *SignPath Foundation* as the publisher. The owner applies, uses two-step sign-in and approves each version |
| [Azure or a certificate seller](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options) | Paid | Windows shows the owner's name |

The build is not connected to either yet. That is done once one is chosen. A new signature can still show the warning until enough people have used it.

## Rules

- Never put a certificate, key or password in the repository, an issue or a chat. GitHub's secrets are the only place for them.
- Keep a copy of the `.p12` file somewhere safe. Revoke the certificate at Apple if it is ever lost.
