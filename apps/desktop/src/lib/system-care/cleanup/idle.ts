import { shallowRef } from 'vue';
import type { CareItem } from '@/bindings/CareItem';
import type { CareProgram } from '@/bindings/CareProgram';
import type { CareResult } from '@/bindings/CareResult';
import { call } from '@/lib/bridge';

const work: Record<CareProgram, string> = {
  Node: 'npm, pnpm or Yarn is installing something',
  Python: 'pip is installing something',
  Java: 'Gradle is building something',
};
export function openProgram(program: CareProgram, builds = false) {
  return `${program} is open. If ${builds ? 'it is building or installing something' : work[program]} now, wait until it has finished.`;
}
/** Build folders of projects can be in use by a build as well as by an installation. */
export function hasBuilds(items: readonly CareItem[]) {
  return items.some((item) => item.source.startsWith('Project builds'));
}
export function openPrograms(items: readonly CareItem[]) {
  return [...new Set(items.flatMap((item) => item.open ?? []))];
}
/** One note for each open program, with what it could be doing to these items. */
export function openNotes(items: readonly CareItem[]) {
  return openPrograms(items).map((program) => {
    const builds = hasBuilds(items.filter((item) => item.open?.includes(program)));
    return { program, builds, words: openProgram(program, builds) };
  });
}

/**
 * Asks about programs that could be installing or building something. The engine changes nothing before the
 * answer, and asks again when another such program started since then.
 */
export function useIdle() {
  const question = shallowRef<{ programs: CareProgram[]; again: boolean; builds: boolean }>();
  let reply: ((idle: boolean) => void) | undefined;
  function answer(idle: boolean) {
    question.value = undefined;
    reply?.(idle);
    reply = undefined;
  }
  /** `ended` says that the person stopped. Then nothing is asked and no other change is sent. */
  async function run(
    items: CareItem[],
    change: (items: CareItem[]) => Promise<CareResult>,
    ended: () => boolean,
  ): Promise<CareResult> {
    const told = new Set<CareProgram>();
    const left: CareResult['outcomes'] = [];
    let todo = items;
    let result: CareResult = { batch: '', outcomes: [] };
    while (todo.length) {
      result = await change(todo);
      const asked = result.batch ? [] : result.outcomes.filter((o) => o.status === 'ask');
      if (!asked.length) break;
      const programs = [...new Set(asked.flatMap((o) => o.open ?? []))];
      const ids = new Set(asked.map((o) => o.id));
      const builds = hasBuilds(todo.filter((item) => ids.has(item.id)));
      const idle =
        !ended() &&
        (await new Promise<boolean>((resolve) => {
          reply = resolve;
          question.value = { programs, again: programs.some((p) => told.has(p)), builds };
        }));
      const noted =
        idle &&
        result.question &&
        (await call('careNothingInstalling', { question: result.question }).then(
          () => true,
          () => false,
        ));
      if (noted && !ended()) {
        programs.forEach((p) => told.add(p));
        continue;
      }
      if (ended()) return { batch: '', outcomes: items.map(({ id, name, bytes }) => ({ id, name, bytes, status: 'stopped' })) };
      left.push(...asked);
      todo = todo.filter((item) => !ids.has(item.id));
      result = { batch: '', outcomes: [] };
    }
    if (!left.length) return result;
    // One outcome for each chosen item, in the order of the choice.
    const known = new Map([...left, ...result.outcomes].map((o) => [o.id, o]));
    return { ...result, outcomes: items.flatMap((item) => known.get(item.id) ?? []) };
  }
  return { question, answer, run };
}
