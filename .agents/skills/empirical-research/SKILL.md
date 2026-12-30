---
name: empirical-research
description: Finds evidence before committing when the answer is not known. Use for unexplained behaviour, unknown bottlenecks, feasibility or compatibility questions, new engines, technologies or dependencies, and choices between realistic alternatives where a wrong pick is costly. Not for well-understood work, or a cause already visible in the code.
---

# Empirical research

1. **Ask one question.** Write down what is unknown, the limits any answer must respect, and which result would change the decision. Stop when it is answered.
2. **Read what is known.** Look at the code involved, then "Engines", "Decisions worth knowing" and "Engine compatibility" in the [architecture](../../../docs/architecture.md), the [limitations reference](../../../docs/limitations-reference.md), [benchmarks](../../../docs/benchmarks.md), [recognition](../../../docs/recognition.md) for text recognition, and `git log` for the files. A finding holds while its version, system and code path are the same. Otherwise test it again.
3. **Reproduce or profile before explaining.** A cause stays a guess until changing it changes the result.
4. **Look outside only for what the repository cannot answer.** Use the source, documentation, licence and issue tracker of the exact version. Treat a project's claims about its own speed as claims.
5. **Compare real options,** including keeping what is there. Check what can rule an option out first: licence, offline use, isolation of untrusted files, Linux, macOS and Windows. Then compare size, memory, speed, output quality and upkeep.
6. **Run the smallest experiment that separates the options.** Use made-up files, keep trial code and downloads out of the repository, and fix how the result will be judged before running it.
7. **Decide.** Recommend one option with the evidence and what would change your mind. Build it when the task allows that. Testing something is not permission to adopt it: steps under "Ask the owner first" in [AGENTS.md](../../../AGENTS.md) still need the owner.

Keep apart what you measured, what a source says and what you infer. Name the systems you did not test. Never report a run, number or check that did not happen.

Record measurements worth keeping where "Documents to keep true" in `AGENTS.md` says, and working notes in `.private/`. Do not write a separate report unless asked.
