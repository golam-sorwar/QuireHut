import type { CareItem } from '@/bindings/CareItem';

export function download(source: string) {
  return [
    'npm downloads',
    'pip downloads',
    'Homebrew downloads',
    'Cargo downloads',
    'Composer downloads',
    'Go module downloads',
    'Yarn downloads',
  ].includes(source);
}

export function rebuildableCache(source: string) {
  return (
    source.endsWith(' · compiled scripts') ||
    source.endsWith(' · GPU cache') ||
    ['Chrome · ', 'Chromium · ', 'Edge · ', 'Brave · ', 'Vivaldi · ', 'Arc · ', 'Opera · ', 'Firefox · ', 'Safari · '].some(
      (prefix) => source.startsWith(prefix),
    ) ||
    [
      'Zoom · cache',
      'Slack · cache',
      'Discord · cache',
      'Teams · cache',
      'Obsidian · cache',
      'Thumbnail cache · verified',
      'Flatpak font and shader caches',
      'Go build cache',
      'golangci-lint cache',
      'Gradle build cache',
      'NuGet HTTP cache',
    ].includes(source)
  );
}

export function oldLogs(source: string) {
  return source.endsWith(' · old logs') || source === 'App logs' || source === 'Linux app logs';
}

export function needsTypedDelete(items: readonly CareItem[]) {
  return !items.length || items.some((item) => !rebuildableCache(item.source));
}

export function consequence(source: string, browser: boolean, leftover: boolean) {
  if (browser) return 'Pages may need a fresh download.';
  if (leftover) return 'Keep if you plan to reinstall.';
  if (source === 'Old installers') return 'An .exe or .AppImage may be the app itself. Keep anything you still run.';
  if (source.startsWith('Project builds'))
    return 'The next build will take longer. Files shared with a package store are not counted, because they free no space.';
  if (source === 'Xcode · DerivedData') return 'Xcode builds and indexes this project again. That can take a while.';
  if (['CocoaPods cache', 'Yarn downloads'].includes(source)) return 'The next install downloads these packages again.';
  if (['Diagnostic reports', 'Windows crash dumps', 'Windows error reports'].includes(source))
    return 'Nothing makes these again. Keep them if you are still looking into a crash.';
  if (oldLogs(source))
    return 'Apps write new logs, but the old ones do not come back. Keep them if you are looking into a problem.';
  if (source === 'Windows temp files') return 'Close your apps first. An app can keep work here that you did not save.';
  if (source === 'Thumbnail cache · verified') return 'Originals were verified; thumbnails regenerate automatically.';
  if (source.startsWith('Thumbnail cache')) return 'Missing originals can prevent a rebuild.';
  if (download(source)) return 'Offline installs may need these files.';
  if (rebuildableCache(source)) return 'Rebuilds automatically the next time the app runs.';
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
