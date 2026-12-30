import type { OpenedFile } from '@/bindings/OpenedFile';
import { shallowRef } from 'vue';
export type Step = {
  op: 'group' | 'long' | 'wide' | 'join' | 'append';
  key: string;
  files: (OpenedFile & { include: boolean })[];
};
export const sequence = shallowRef<Omit<Step, 'files'>[]>([]);
export function remember(items: Step[]) {
  sequence.value = items.map(({ op, key }) => ({ op, key }));
}
