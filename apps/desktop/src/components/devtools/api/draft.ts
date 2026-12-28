import type { ApiProject } from '@/bindings/ApiProject';
import { call } from '@/lib/bridge';

// A single writer also orders the last pending edit before a subsequent clear.
let queue = Promise.resolve();
export function writeDraft(project: ApiProject | null, failed: () => void) {
  queue = queue
    .then(async () => {
      await call('apiStudio', { ask: { act: 'draft', project } });
    })
    .catch(failed);
  return queue;
}
/** The work that was left unsaved last time, after everything that is still being written. */
export async function readDraft() {
  await queue;
  return (await call('apiStudio', { ask: { act: 'recover' } })) as ApiProject | null;
}
