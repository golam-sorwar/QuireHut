---
name: project-goals
description: Sets measurable success criteria for QuireHut work and checks for regressions against the project's own targets. Use when a task must improve or protect speed, memory, size, scalability, output quality, reliability or accessibility, or when a substantial feature or replacement needs acceptance criteria. Not for work that one existing test or a look at the result already settles.
---

# Project goals

## Before the change

Write down one to three criteria that decide success. Each has a starting value, a target and the command or check that measures it.

- Take the target from the sources below. If there is none, use the measured starting value and "no worse", and say that the project has no target. Do not invent one.
- Add what could pay for the gain: memory for speed, quality for size, accuracy for fewer steps.
- Leave out goals the change cannot affect.

## Measuring

- Measure before and after on the same machine, build profile and input. Repeat, give the median and the spread, and note other load.
- A debug build or a page in the test browser says nothing about the packaged application. Name what was measured and what was left out.
- Report a missed target as missed. Report what you could not measure as not measured.

## Sources

- **Startup, idle use, first page, memory, cancelling:** "Performance targets" in the [specification notes](../../../docs/specification-notes.md). Earlier values are in [performance](../../../docs/performance.md), and how they were measured is in [benchmarks](../../../docs/benchmarks.md).
- **Engine speed and memory:** `node scripts/measure.mjs`, with `--sheets` for spreadsheets and `--long` for growth over time. For Browser, `scripts/measure-browser.py`.
- **Built page size:** `node scripts/size-guard.mjs` after `pnpm build`, against `packaging/size-baseline.json`. Growth over the limit needs a written reason. Do not run `--update` to make it pass.
- **Installer size:** run the same script with `--package <folder> --target <name>` on the collected installers before adding updater files. It checks each installer and the total against the recorded release. A missing installer or baseline blocks the check.
- **Large files:** [limits reference](../../../docs/limits-reference.md) and the `workbook-million` workflow.
- **Recovery and queues:** `crates/broker/tests/queue.rs` and the tests beside the changed code.
- **Output quality and compatibility:** an independent reader, [formats](../../../docs/formats.md) and the [limitations reference](../../../docs/limitations-reference.md).
- **Ease of use and accessibility:** steps to finish the task before and after, and the `access`, `studio-design` and `workspace-keys` workflows.
- **Upkeep and growth:** new dependencies, duplicated parts and places that must change for the next similar feature.
- **Privacy and connections:** `node scripts/test-offline.mjs`. Only a network trace can rule out short connection attempts.
