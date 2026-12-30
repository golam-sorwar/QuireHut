---
name: design-principles
description: Guides choices about how QuireHut looks, works and is built. Use when a task must settle a product, workflow, navigation, interface, architecture, cross-module or dependency design that people or later code will live with. Not for questions, typos, mechanical edits, or fixes whose correct behaviour is already clear.
---

# Design principles

Use these to choose between designs. [AGENTS.md](../../../AGENTS.md) and the [specification notes](../../../docs/specification-notes.md) win over anything here.

When two principles pull apart, the earlier one wins:

1. **Files, privacy and existing features stay safe.** Drop a design that risks one of them, however fast or simple it is.
2. **Little effort for the person.** Fewer steps, a good default instead of a new setting, and full use by keyboard and screen reader.
3. **Fast and light.** Load a part when it is first opened, stop it when it is idle, and do nothing in the background that the person did not turn on.
4. **Plain code.** The design with fewer parts, and no layer for a need that does not exist yet.

## Interface

- The same thing has the same name, place, shortcut and gesture everywhere. Look at how the neighbouring screens do it first.
- Build studio screens from `apps/desktop/src/components/work` and follow "Studio design" in the [architecture](../../../docs/architecture.md). Improve a shared part instead of making a second version of it.
- When a tool for the job exists, extend it or add a way into it. Do not add a second tool.

## Structure

- Start from the engines, operations and shared parts in the architecture page. A new dependency has to do something they cannot be extended to do.
- Put work behind the shared operations, so that the page, batches, recipes and the command line all get it.
- Make a large or rarely used part optional. Everything else must work when it is off or missing.
- Settle what happens on Linux, macOS (both processors) and Windows before choosing. Where one of them cannot do it, design what the person sees there.

## Connections

Process locally by default. A module may be offline, hybrid or online-first only as far as `AGENTS.md` and the specification notes allow that module. Permission for one, such as Browser or API Studio, never extends to another. Online parts are optional, start from an explicit action, and leave local work usable without a connection. Ask the owner before designing in any new network use.

## Recording a choice

Explain a choice that is hard to reverse in a sentence or two, with the alternative you rejected. If later work must respect it, add it to "Decisions worth knowing" in the architecture page.
