import { computed, shallowReactive, watch } from 'vue';
import type { Place } from './links/place';
import { call } from '@/lib/bridge';
import { apiLink, rememberOrigin } from '@/lib/sendTo/route';
import { activeId, openTool, openFiles, openReminder, tabs } from '@/lib/store';

type Arrival = { place: Place; note: string };
const requests = shallowReactive(new Map<string, Arrival>());

export async function openLinked(place: Place, note: string) {
  const found = await call('openPlace', { id: place.id });
  if (place.request) {
    const id = activeId.value;
    openTool('developer-tools', [], { utility: 'api', routeSerial: Date.now() });
    if (id === activeId.value) throw Error();
    apiLink.value = { file: found, request: place.request };
    rememberOrigin({ id });
    return;
  }
  // Match a broker-verified file identity, never just a displayed name.
  const source =
    tabs
      .flatMap((t) =>
        t.kind === 'document'
          ? [t.file]
          : t.kind === 'tool' && ['document-studio', 'data-studio'].includes(t.tool)
            ? t.files.slice(0, 1)
            : [],
      )
      .find((f) => f.revision && f.revision === found.revision && f.name === found.name) ?? found;
  for (const key of requests.keys()) {
    if (!tabs.some((t) => (t.kind === 'document' ? t.file.handle === key : t.kind === 'tool' && t.files[0]?.handle === key)))
      requests.delete(key);
  }
  await openFiles([source]);
  requests.set(source.handle, { place, note });
}

export function usePlace(handle: () => string | undefined, arrive: (place: Place) => void) {
  const current = computed(() => requests.get(handle() ?? ''));
  watch(
    current,
    (r) => {
      if (r) arrive(r.place);
    },
    { immediate: true, flush: 'post' },
  );
  return computed(() => !!current.value);
}
export function backToNote(handle: string) {
  const r = requests.get(handle);
  if (r) openReminder(r.note);
}
export function selectedLocation(cells: string, rows: readonly number[], columns: readonly number[]) {
  const coordinates = (s: string) => {
    const m = /^([A-Z]{1,3})(\d{1,7})$/.exec(s);
    if (!m) return;
    const c = columns.indexOf([...m[1]!].reduce((n, x) => n * 26 + x.charCodeAt(0) - 64, 0)) + 1;
    const r = rows.indexOf(Number(m[2])) + 1;
    if (r && c) return [r, c] as const;
  };
  const [a, b] = cells.split(':');
  const first = coordinates(a ?? ''),
    last = b ? coordinates(b) : first;
  if (first && last) return [...first, ...last] as const;
}
