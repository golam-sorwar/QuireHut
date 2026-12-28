import { nextTick, shallowReactive, shallowRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { activeId, tabs, closing, locked } from '@/lib/store';
import { incoming, type WordInput } from '@/words/inbox';
export type RunInput = { file: OpenedFile; sheet?: string; reading?: import('@/notes/links/place').Place['reading'] };
export const apiLink = shallowRef<{ file: OpenedFile; request: number }>();
export const apiInput = shallowRef<RunInput>();
export const chooseServer = shallowRef(false);
export const reminderInput = shallowRef<{ id: string; key?: string | undefined; task?: string | undefined }>();
type Origin = { id: string; focus?: HTMLElement };
export const returns = shallowReactive(new Map<string, Origin>());
export function toWord(input: WordInput) {
  if (locked.value || closing.value) throw new Error();
  const id = 'sent-' + crypto.randomUUID();
  incoming.set(id, input);
  tabs.push({ id, kind: 'tool', title: input.name, tool: 'document-studio', files: [] });
  activeId.value = id;
}
export function rememberOrigin(origin: Origin) {
  const id = activeId.value;
  if (id === origin.id || !tabs.some((t) => t.id === origin.id)) return;
  // A -> B -> A returns to the original tab instead of creating a loop.
  let target = origin.id;
  const seen = new Set<string>();
  while (!seen.has(target)) {
    seen.add(target);
    const from = returns.get(target);
    if (!from) break;
    if (from.id === id) {
      returns.delete(target);
      return;
    }
    target = from.id;
  }
  returns.set(id, origin);
}
export function goBack() {
  const origin = returns.get(activeId.value);
  if (!origin || !tabs.some((t) => t.id === origin.id)) return;
  returns.delete(activeId.value);
  activeId.value = origin.id;
  void nextTick(() => {
    if (origin.focus?.isConnected) origin.focus.focus();
  });
}
