import type { CareItem } from '@/bindings/CareItem';

export function download(source: string) {
  return [
    'npm downloads',
    'pip downloads',
    'Homebrew downloads',
    'Cargo downloads',
    'Composer downloads',
    'Go module downloads',
  ].includes(source);
}

export function rebuildableCache(source: string) {
  return (
    source.endsWith(' · compiled scripts') ||
    ['Chrome · ', 'Chromium · ', 'Edge · ', 'Brave · ', 'Vivaldi · ', 'Firefox · '].some((prefix) => source.startsWith(prefix))
  );
}

export function needsTypedDelete(items: readonly CareItem[]) {
  return !items.length || items.some((item) => !rebuildableCache(item.source));
}

export function consequence(source: string, browser: boolean, leftover: boolean) {
  if (browser) return 'Pages may need a fresh download.';
  if (leftover) return 'Keep if you plan to reinstall.';
  if (source.startsWith('Thumbnail cache')) return 'Missing originals can prevent a rebuild.';
  if (download(source)) return 'Offline installs may need these files.';
  return 'Check whether you can replace this cache.';
}

export function cacheImpact(items: readonly CareItem[], kept: ReadonlySet<string>, offline: boolean, days: number, at: number) {
  const groups = new Map<string, { name: string; size: number; count: number; indices: number[]; protected: boolean }>();
  const blocked = new Set<number>();
  let protectedBytes = 0;
  items.forEach((item, index) => {
    const protect = kept.has(item.source) || (offline && download(item.source));
    const group = groups.get(item.source) ?? {
      name: item.source,
      size: 0,
      count: 0,
      indices: new Array<number>(),
      protected: protect,
    };
    const recent = days > 0 && (!item.modified || at - item.modified < days * 86400000);
    if (protect || recent) {
      blocked.add(index);
      protectedBytes += item.bytes;
    } else group.indices.push(index);
    group.count++;
    group.size += item.bytes;
    groups.set(item.source, group);
  });
  return { groups: [...groups.values()].sort((a, b) => b.size - a.size), blocked, protectedBytes };
}
