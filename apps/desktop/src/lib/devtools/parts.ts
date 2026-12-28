/** Loads each developer tool from the application when it is first opened. After that it opens at once. */
import { shallowReactive } from 'vue';
import type { DevToolId } from './catalogue';

export type DevPart = 'json' | 'text' | 'utilities' | 'diagnostics' | 'design' | 'email' | 'codes' | 'api';

const parts: Record<DevToolId, DevPart> = {
  structured: 'json',
  codegen: 'json',
  text: 'text',
  utilities: 'utilities',
  'logs-env': 'diagnostics',
  'http-jwt': 'diagnostics',
  design: 'design',
  email: 'email',
  codes: 'codes',
  api: 'api',
};
export const partOf = (id: DevToolId): DevPart => parts[id];

export const loaders = {
  json: () => import('@/components/studio/JsonStudio.vue'),
  text: () => import('@/components/devtools/TextTransformWorkspace.vue'),
  utilities: () => import('@/components/devtools/UtilitiesWorkspace.vue'),
  diagnostics: () => import('@/components/devtools/DiagnosticsWorkspace.vue'),
  design: () => import('@/components/devtools/DesignWorkspace.vue'),
  email: () => import('@/views/EmailSandboxView.vue'),
  codes: () => import('@/components/devtools/CodesWorkspace.vue'),
  api: () => import('@/components/devtools/api/ApiStudio.vue'),
};
type Tools = { [P in DevPart]: Awaited<ReturnType<(typeof loaders)[P]>>['default'] };

/** The tools that can be drawn without waiting. */
export const ready = shallowReactive<Partial<Tools>>({});
const underway: Partial<Record<DevPart, Promise<boolean>>> = {};

/** Says whether the tool is there. A failure is not remembered, so asking again tries again. */
export function loadPart(part: DevPart): Promise<boolean> {
  if (ready[part]) return Promise.resolve(true);
  return (underway[part] ??= loaders[part]()
    .then(
      (module) => {
        Object.assign(ready, { [part]: module.default });
        return true;
      },
      () => false,
    )
    .finally(() => delete underway[part]));
}
