/** Labels kept beside each capture in details.json, never inside the capture or its file. */

export interface CaptureMeta {
  title: string;
  tags: string[];
  favourite: boolean;
}

export interface CaptureMetaFields {
  title?: unknown;
  tags?: unknown;
  favourite?: unknown;
}

export function cleanTitle(value: unknown): string {
  return typeof value === 'string' ? value.trim().slice(0, 200) : '';
}

export function cleanTag(value: unknown): string {
  if (typeof value !== 'string') return '';
  return value.trim().slice(0, 32);
}

export function detailsOf(item: CaptureMetaFields | null | undefined): CaptureMeta {
  if (!item) return { title: '', tags: [], favourite: false };
  const tags = Array.isArray(item.tags) ? [...new Set(item.tags.map(cleanTag).filter(Boolean))].slice(0, 50) : [];
  return { title: cleanTitle(item.title), tags, favourite: item.favourite === true };
}

/** The body saved in details.json through the note step. */
export function detailsBody(meta: CaptureMeta): {
  version: number;
  title: string;
  tags: string[];
  favourite: boolean;
  source: string;
} {
  return { version: 1, title: cleanTitle(meta.title), tags: [...meta.tags], favourite: !!meta.favourite, source: 'capture' };
}

export function tagCounts(items: readonly CaptureMetaFields[]): { name: string; count: number }[] {
  const counts = new Map<string, number>();
  for (const item of items) {
    for (const tag of detailsOf(item).tags) counts.set(tag, (counts.get(tag) ?? 0) + 1);
  }
  return [...counts].map(([name, count]) => ({ name, count })).sort((a, b) => a.name.localeCompare(b.name));
}

/** Words that describe a kind of capture, so search accepts either the tool name or its result. */
export function kindWords(kind: string): string {
  return kind === 'recording' ? 'recording video record' : 'screenshot picture image shot';
}

export function dateWords(createdAt: number): string {
  const ms = createdAt > 0 && createdAt < 1e12 ? createdAt * 1000 : createdAt;
  if (!Number.isFinite(ms) || ms <= 0) return '';
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return '';
  const year = d.getFullYear();
  const month = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  const iso = d.toISOString().slice(0, 10);
  const named = d.toLocaleDateString('en', { year: 'numeric', month: 'short', day: 'numeric' });
  return `${iso} ${year}-${month}-${day} ${named}`;
}
