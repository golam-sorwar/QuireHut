---
name: public-text
description: Which documents to update after a change, and the exact words QuireHut uses in public. Use when a change alters what people see, a limit, a format, privacy or speed, when a tool is added, and for any text on the website, in the README, the help or the app about what QuireHut is. Not for code that nobody notices.
---

# Public text

The documents are long. Find the heading with a search, read that part only, and change that part only. Do it once, at the end of the job.

## Documents to keep true

| When you change | Update |
| --- | --- |
| Something people see or use | `CHANGELOG.md`, `docs/help.md`, and the README if it is a main feature |
| What is supported, or a gap | `docs/limitations-reference.md` in full, and `docs/limitations.md` and `docs/formats.md` in plain words |
| A limit | `docs/limits-reference.md` with its source, and `docs/limits.md` in plain words |
| Structure or an engine | `docs/architecture.md` and "Where things belong" in `AGENTS.md` |
| Protection, permissions or parsing | `SECURITY.md` |
| Speed or memory | `docs/performance.md` and `docs/benchmarks.md`, with numbers you measured |
| Working notes, progress and release evidence | `.private/`, which Git ignores. Never `docs` or a commit. A gap that people notice also goes in `docs/limitations.md` |

Keep two kinds of readers apart. Everyday pages explain what a person sees and does, without code, file paths or developer terms. Technical details go to the technical pages. `docs/.vitepress/audience.mjs` lists both, and the site build checks the words.

Write short sentences in plain English. Mark partial things as partial. Never write a number, a test result or a supported system that you have not seen.

## Words to use

Every page tells one story. Use these texts exactly, so that adding a tool never makes another page false.

- **Headline:** One free app for everyday files
- **Description:** Edit PDFs, shrink photos, compare spreadsheets and trim videos in one free app for Windows, Mac and Linux.
- **The three promises:** the full form stands at the top of [AGENTS.md](../../../AGENTS.md). It goes in the README, the home page, the privacy page and Settings. The short form is for lists, badges and footers: Works offline by default · Originals stay safe · Honest about limits. Keep the order.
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

## When you add a tool

1. Give the new tool one connection label.
2. Add it to the catalogue and, if it connects, one row to the privacy table.
3. State its limits in `docs/limitations.md`.
4. Leave the headline and the promises as they are.

The catalogue is `apps/desktop/src/lib/tools.ts` for the app and `docs/.vitepress/theme/catalog.js` for the website. The privacy table is the first table of `docs/privacy.md`.
