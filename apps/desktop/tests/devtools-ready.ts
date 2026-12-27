import { loadPart, loaders, type DevPart } from '@/lib/devtools/parts';

/** For tests about the tools themselves, not about loading them. devtools-loading.test.ts checks that. */
export async function everyToolReady() {
  for (const part of Object.keys(loaders) as DevPart[]) if (!(await loadPart(part))) throw new Error(`${part} did not load`);
}
