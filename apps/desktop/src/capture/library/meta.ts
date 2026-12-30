/** Favourites and tags kept beside a capture, never inside the capture or its file. */
import { ref } from 'vue';

export interface CaptureMeta {
  favourite: boolean;
  tags: string[];
}

const KEY = 'quirehut-capture-meta';

function cleanTag(value: unknown): string {
  if (typeof value !== 'string') return '';
  return value.trim().slice(0, 32);
}

function read(): Record<string, CaptureMeta> {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {};
    const out: Record<string, CaptureMeta> = {};
    let count = 0;
    for (const [id, value] of Object.entries(raw)) {
      if (count >= 500) break;
      if (!id || !value || typeof value !== 'object') continue;
      const item = value as { favourite?: unknown; tags?: unknown };
      const tags = Array.isArray(item.tags) ? [...new Set(item.tags.map(cleanTag).filter(Boolean))].slice(0, 20) : [];
      out[id] = { favourite: !!item.favourite, tags };
      count++;
    }
    return out;
  } catch {
    return {};
  }
}

const state = ref<Record<string, CaptureMeta>>(read());

function save() {
  try {
    localStorage.setItem(KEY, JSON.stringify(state.value));
  } catch {
    // Favourites and tags are optional labels; capture itself never depends on them.
  }
}

function metaOf(take: string | undefined): CaptureMeta {
  if (!take) return { favourite: false, tags: [] };
  return state.value[take] ?? { favourite: false, tags: [] };
}

export function isFavourite(take: string | undefined): boolean {
  return metaOf(take).favourite;
}

export function toggleFavourite(take: string | undefined): void {
  if (!take) return;
  const current = metaOf(take);
  state.value = { ...state.value, [take]: { ...current, favourite: !current.favourite } };
  save();
}

export function tagsOf(take: string | undefined): string[] {
  return metaOf(take).tags;
}

export function addTag(take: string | undefined, value: string): boolean {
  const tag = cleanTag(value);
  if (!take || !tag) return false;
  const current = metaOf(take);
  if (current.tags.includes(tag) || current.tags.length >= 20) return false;
  state.value = { ...state.value, [take]: { ...current, tags: [...current.tags, tag] } };
  save();
  return true;
}

export function removeTag(take: string | undefined, tag: string): void {
  if (!take) return;
  const current = metaOf(take);
  state.value = { ...state.value, [take]: { ...current, tags: current.tags.filter((item) => item !== tag) } };
  save();
}

export function tagCounts(takes: readonly string[]): { name: string; count: number }[] {
  const counts = new Map<string, number>();
  for (const take of takes) for (const tag of tagsOf(take)) counts.set(tag, (counts.get(tag) ?? 0) + 1);
  return [...counts].map(([name, count]) => ({ name, count })).sort((a, b) => a.name.localeCompare(b.name));
}

/** Drops labels for takes that are no longer shown, keeping the list bounded. */
export function pruneMeta(keep: ReadonlySet<string>): void {
  const next = Object.fromEntries(Object.entries(state.value).filter(([id]) => keep.has(id)));
  if (Object.keys(next).length === Object.keys(state.value).length) return;
  state.value = next;
  save();
}
