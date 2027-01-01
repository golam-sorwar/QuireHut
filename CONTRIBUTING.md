# Contributing

## Start here

Use a fork and a focused branch. Open a pull request against `main` with a description, test evidence and any limitations. The maintainer reviews contributions. Address review feedback and resolve open conversations before merging. See the [code of conduct](CODE_OF_CONDUCT.md).

Use synthetic fixtures. For security concerns, follow the [private reporting process](SECURITY.md).

## Feedback and response expectations

QuireHut is maintained by one person on a best-effort schedule. There is no guaranteed reply time, though reports about data loss, broken saves, or security issues are looked at first.

When reporting a problem, share only synthetic examples and never attach private or confidential documents, passwords, credentials, or sensitive screenshots.

Use [GitHub Discussions](https://github.com/golam-sorwar/QuireHut/discussions) for public questions and tips, [GitHub Issues](https://github.com/golam-sorwar/QuireHut/issues/new/choose) for bug reports and feature ideas, and [info@golamsorwar.com](mailto:info@golamsorwar.com) if you do not have a GitHub account. Keep security reports strictly separate via [private vulnerability reports](https://github.com/golam-sorwar/QuireHut/security/advisories/new).

## Documentation only

Edit the relevant Markdown page under `docs`. The [documentation guide](docs/developers.md#preview-the-documentation) covers the isolated site build and preview. No desktop build is needed for writing guides. **Pull request checks** builds the site for every pull request. Only the main branch deploys it to GitHub Pages.

## Set up

You need Rust (stable), Node 26, pnpm 12 and NASM.

| System | Also install |
| --- | --- |
| Ubuntu 24.04 | `libwebkit2gtk-4.1-dev libheif-dev libheif-examples libheif-plugin-x265`; for the video and sound engine `cmake meson ninja-build pkgconf`; for tests `qpdf poppler-utils openssl tesseract-ocr{,-por,-spa,-ben} libreoffice` |
| macOS 12 or later | Xcode command line tools, `brew install libheif nasm cmake meson pkgconf`; for tests `qpdf poppler openssl@3 tesseract tesseract-lang` and LibreOffice |
| Windows 10 or later | Visual Studio Build Tools with the C++ workload, WebView2; for tests `qpdf poppler openssl tesseract` and LibreOffice |

The tests also need Python 3 with a few packages. `scripts/test.sh` finds them in `vendor/test-python`, or in an activated environment, and says so before it builds when they are missing:

```sh
python3 -m venv vendor/test-python
vendor/test-python/bin/python3 -m pip install python-docx python-pptx openpyxl pillow numpy
```

`cargo install cargo-nextest --locked` is optional. With it the Rust tests run side by side.

```sh
node scripts/setup.mjs                 # pinned PDF engine and background model
cd apps/desktop && pnpm install && cd ../..
```

The video and sound engine is only needed to work on those tools and to build installers. `node scripts/ffmpeg.mjs` compiles it from pinned sources in about ten minutes and keeps it in `vendor/ffmpeg` until the build steps in the script or its pins in `packaging/engines.json` change. After a change to the build steps, run `node scripts/ffmpeg.mjs --recipe > scripts/ffmpeg-recipe.txt`, which gives the engines stored by CI a new name. The compilers write to `vendor/logs/ffmpeg.log`. The Windows programs are built on Linux, with `g++-mingw-w64-x86-64-posix` and `node scripts/ffmpeg.mjs windows-x64`; to build an installer on Windows, copy `vendor/ffmpeg` over from there. Reading HEVC is switched off by `readHevc` in `packaging/engines.json` until the owner decides about its patents.

## Fast verification

Use [AGENTS.md](AGENTS.md) as the shared guide for human and AI-assisted changes. Claude Code and Gemini CLI import it. For tools without automatic discovery, include it explicitly.

`node scripts/check.mjs` reads what you changed since your branch left `main`: formats, rules, lints and types. Add `--tests` to run the nearest tests too, or `--all` once at the end for everything that your system can check. It needs no private files and works in a fresh copy.

A second worktree needs no second download: `node scripts/setup.mjs --from /path/to/first` links the engines of the first one. On a disk that can share blocks between files, such as APFS or Btrfs, it also takes over the libraries that were compiled there.

After setup run `node scripts/test-cli.mjs` on any platform. Add `--heif` when testing a libheif-enabled worker. The script runs both binaries with matching Cargo settings. Tests use synthetic inputs and check exit codes 0 (success), 1 (item failure) and 2 (invalid request). Password prompts require an interactive terminal. Never pass passwords as arguments.

Run the local checks first, and keep the pull request a draft while you still change it. Once it is ready for review, GitHub runs only **Pull request checks**: the title, the repository rules, the scripts, formatting, the page tests and the website, on one Linux machine. The engine, the other systems and the installers are tested in full on the frozen commit of a release. Say in the pull request what you ran yourself and on which system.

The Office test uses Python isolated mode. Install packages in an activated virtual environment and verify with `python -I -c "import docx, pptx, openpyxl, PIL, numpy"`. The HEIC fixture needs an actual working HEVC encoder.

## Everyday commands

| Task | macOS and Linux | Windows |
| --- | --- | --- |
| Run the application | `scripts/dev.sh` | `scripts\dev.cmd` |
| Check what you changed | `node scripts/check.mjs` | `node scripts/check.mjs` |
| Run every test | `scripts/test.sh` | `scripts\test.cmd` |
| Check the code for other systems, as far as this computer can | `node scripts/platforms.mjs` lists what it can do | Only Linux, with Docker |
| Try many random edits on a PDF | `cargo run -p ff-pdf --example stress file.pdf 1 100` | the same |
| Build an installer | `node scripts/package.mjs` | `node scripts/package.mjs` |
| Build an installer sooner, only to try it here | `node scripts/package.mjs --trial` | the same |

`node tests/ui/run.mjs` drives complete workflows in Chromium against the real engine. It needs `apps/desktop/dist`, so run `pnpm build` first.

## Rules

[AGENTS.md](AGENTS.md) has the complete rules for structure, tests, commits and documents. In short:

1. Never commit personal files, keys or certificates. Fixtures come from `tests/fixtures/make.py`, are made inside a test, or are the synthetic pages in `crates/pdf/tests/made`.
2. Never weaken a safety rule to make a test pass. The rules are in `docs/specification-notes.md`.
3. Nothing may add the name of the application, its author or the computer's user to a person's files.
4. New operations go in `crates/core/src/ops.rs` first. The page, batches, recipes and command line then share them.
5. Say what a result lost. Add a warning code in the engine and plain words in `apps/desktop/src/lib/format.ts`.
6. While you work, run `node scripts/check.mjs`. It compiles and lints what you changed. Once, before the pull request is ready for review: `cargo fmt`, `cargo check-all`, `pnpm format`, `pnpm build` and the tests. After a dependency change also run `node scripts/notices.mjs`.

## Publish a version

1. Set the same version in `Cargo.toml` and `apps/desktop/package.json`. Update `Cargo.lock`, `CHANGELOG.md` and the links and heading in `docs/release-notes.md`. Run `node scripts/notices.mjs` to refresh the notices and SBOM.
2. Follow the [release checklist and signing instructions](docs/signing.md#prepare-and-publish-release). Keep `main` on the chosen commit until publication.
3. The owner selects `main` in **Actions → Prepare and Publish Release**, enters the version without the leading `v` and chooses whether to authorise publication. Leave publication off for a private draft.
4. The workflow reuses matching production checks, builds and tests the installers once and verifies the signed updates. Publication promotes the exact verified draft. Check the public downloads, the website pull request and the Pages deployment in the report.

## Refresh the screenshots

Run the normal project setup first. From the repository root, build the desktop interface, the two native programs used by the browser tests, and the command line, which packs the pictures as WebP. Use the same feature flags as your development build.

```sh
pnpm --dir apps/desktop build
cargo build --locked -p ff-harness -p ff-worker -p ff-cli
node tests/ui/screenshots.mjs
```

The script uses Playwright, Chromium and the synthetic files from `tests/fixtures/make.py`. Set `FF_CHROMIUM` to use an existing Chromium executable. Set `FF_SHOTS` to preview in another directory. Check the eight captures for loaded previews, correct branding, accidental personal details and readable labels before committing. Keep the filenames stable because the installer smoke test also uses `home-light.webp` for image conversion and OCR.
