import type { CareItem } from '@/bindings/CareItem';
import type { PlanKind } from '../check';
import { bytes, plural } from '@/lib/format';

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

/** What to close before the cache of a package or build tool can move. */
export function toolToClose(source: string) {
  const tools: Record<string, string> = {
    'npm downloads': 'npm, pnpm and Yarn',
    'Yarn downloads': 'npm, pnpm and Yarn',
    'pip downloads': 'pip',
    'Homebrew downloads': 'Homebrew and other Ruby programs',
    'Cargo downloads': 'Cargo',
    'Composer downloads': 'Composer and other PHP programs',
    'Go module downloads': 'Go',
    'Go build cache': 'Go',
    'golangci-lint cache': 'golangci-lint',
    'Gradle build cache': 'Gradle',
    'NuGet HTTP cache': 'NuGet and .NET',
    'CocoaPods cache': 'CocoaPods, Xcode and other Ruby programs',
  };
  return tools[source] ?? '';
}

const names = new Intl.ListFormat('en-GB');
/** At most three names, so a sentence stays readable. */
export function listed(all: readonly string[]) {
  return names.format(all.length > 4 ? [...all.slice(0, 3), `${all.length - 3} more`] : all);
}
/** Every name, for a sentence that the person confirms. */
export function everyName(all: readonly string[]) {
  return names.format(all);
}

const unnamed = 'any app that uses these files';
/**
 * The apps that only the person can call closed. The broker looks for package and build tools itself: it
 * refuses or asks while one is open, and says so in its answer. Every other source needs the statement.
 */
export function needsStatement({ item }: { item: CareItem }) {
  return !item.open?.length && !toolToClose(item.source) && !item.source.startsWith('Project builds');
}
export function appsToClose(rows: readonly { kind: PlanKind; item: CareItem }[]) {
  const apps = new Set<string>();
  for (const { kind, item } of rows.filter(needsStatement)) {
    const { source } = item;
    const named = (kind === 'cleanup' || kind === 'privacy') && source.includes(' · ') && !source.startsWith('Thumbnail');
    apps.add(named ? source.split(' · ')[0]! : unnamed);
  }
  return [...apps].sort((a, b) => Number(a === unnamed) - Number(b === unnamed));
}

/** These go back to the system only through the Trash. Recovery can delete the others. */
export const onlyTrash: readonly PlanKind[] = ['copies', 'leftovers', 'project', 'folders'];

const final = ['Old installers', 'Windows temp files', 'Diagnostic reports', 'Windows crash dumps', 'Windows error reports'];

/** What a move does and does not do, in the order in which a person asks. */
export function beforeMoving(rows: readonly { kind: PlanKind; item: CareItem }[], days: number | undefined, bin: string) {
  const size = (some: typeof rows) => bytes(some.reduce((sum, row) => sum + row.item.bytes, 0));
  const sources = (some: typeof rows) => listed([...new Set(some.map((row) => row.item.source))]);
  const trash = rows.filter((row) => row.item.decision?.destination === 'trash');
  const released = days ? rows.filter((row) => row.item.releases) : [];
  const never = rows.filter(({ item }) => final.includes(item.source) || oldLogs(item.source));
  const copies = rows.filter((row) => row.kind === 'copies');
  const made = rows.filter((row) => !never.includes(row) && row.kind !== 'copies' && row.kind !== 'leftovers');
  const later = !released.length
    ? trash.length === rows.length
      ? `Files still take up space until you empty ${bin}.`
      : 'You can permanently delete eligible caches afterwards. The change in free space may differ.'
    : released.length === rows.length
      ? `QuireHut deletes the files for good after ${days} days. Until then you can undo.`
      : `QuireHut deletes ${size(released)} for good after ${days} days. The rest waits for you.`;
  return [
    {
      id: 'undo',
      title: 'You can undo it',
      words: `${plural(rows.length, 'item')} in Recovery, on this drive.`,
    },
    { id: 'space', title: 'Moving frees no space yet', words: later },
    ...(trash.length
      ? [
          {
            id: 'trash',
            title: `Only to ${bin} later`,
            words: `${sources(trash)} · ${size(trash)}`,
          },
        ]
      : []),
    ...(never.length
      ? [{ id: 'never', title: 'Nothing makes these again', words: `${sources(never)}. Keep them if unsure.` }]
      : []),
    ...(made.length ? [{ id: 'again', title: 'Downloaded or built again', words: sources(made) }] : []),
    {
      id: 'stays',
      title: 'What stays',
      words: `${copies.length ? 'The original of each copy, your' : 'Your'} settings, sign-ins and everything you leave unticked.`,
    },
  ];
}

/** Says which tools to close after a move that left their caches alone. */
export function busyTools(items: readonly CareItem[], outcomes: readonly { id?: string; status: string }[]) {
  const busy = new Set(outcomes.filter((o) => o.status === 'in-use').map((o) => o.id));
  const names = [...new Set(items.filter((item) => busy.has(item.id)).map((item) => toolToClose(item.source)))].filter(Boolean);
  const asked = outcomes.some((o) => o.status === 'ask');
  return [
    ...(names.length ? [`Left alone because it may be running. Close ${names.join('; ')}, then try again.`] : []),
    ...(asked ? ['Some caches stay where they are, because an open program may be installing something.'] : []),
  ].join(' ');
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
  return !items.length || items.some((item) => (item.decision?.typed ?? item.typed) !== false);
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
    if (!item.decision?.eligible || protect || recent) {
      blocked.add(index);
      protectedBytes += item.bytes;
    } else group.indices.push(index);
    group.count++;
    group.size += item.bytes;
    groups.set(item.source, group);
  });
  return { groups: [...groups.values()].sort((a, b) => b.size - a.size), blocked, protectedBytes };
}
