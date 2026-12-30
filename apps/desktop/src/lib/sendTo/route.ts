import { nextTick, shallowReactive, shallowRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { activeId, tabs, closing, locked } from '@/lib/store';
import { incoming, type WordInput } from '@/words/inbox';
export type RunInput = {
  file: OpenedFile;
  sheet?: string;
  sourceRows?: number[];
  reading?: import('@/notes/links/place').Place['reading'];
};
export const apiLink = shallowRef<{ file: OpenedFile; request: number }>();
export const apiInput = shallowRef<RunInput>();
export const chooseServer = shallowRef(false);
export const reminderInput = shallowRef<{ id: string; key?: string | undefined; task?: string | undefined }>();
type Origin = { id: string; focus?: HTMLElement };
export const returns = shallowReactive(new Map<string, Origin[]>());
export function toWord(input: WordInput) {
  if (locked.value || closing.value) throw new Error();
  const id = 'sent-' + crypto.randomUUID();
  incoming.set(id, input);
  tabs.push({ id, kind: 'tool', title: input.name, tool: 'document-studio', files: [] });
  activeId.value = id;
}
export function rememberOrigin(origin: Origin, id = activeId.value) {
  if (id === origin.id || !tabs.some((t) => t.id === origin.id)) return;
  // A later transfer can reuse a tab. Keep the route as it was at departure.
  const route = [...(returns.get(origin.id) ?? []), origin];
  const previous = route.findIndex((step) => step.id === id);
  if (previous >= 0) returns.delete(origin.id);
  if (previous === 0) returns.delete(id);
  else returns.set(id, previous < 0 ? route : route.slice(0, previous));
}
export function goBack() {
  const route = returns.get(activeId.value);
  const origin = route?.at(-1);
  if (!route || !origin || !tabs.some((t) => t.id === origin.id)) return;
  returns.delete(activeId.value);
  if (route.length > 1) returns.set(origin.id, route.slice(0, -1));
  else returns.delete(origin.id);
  activeId.value = origin.id;
  void nextTick(() => {
    if (activeId.value !== origin.id) return;
    if (origin.focus?.isConnected) origin.focus.focus();
    if (!origin.focus || document.activeElement !== origin.focus) document.getElementById('main')?.focus();
  });
}
