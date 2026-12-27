import type { Section } from './contract';
import type { Observations } from './check';
import { bytes, plural } from '@/lib/format';

export const rooms = {
  overview: ['Overview', 'overview', '#1fa06b', '#0c6645', '#06281d'],
  cleanup: ['Clean up', 'clean', '#17a088', '#08685c', '#04292b'],
  storage: ['Space', 'space', '#1391ae', '#07607c', '#062a45'],
  apps: ['Apps', 'apps', '#4b82f5', '#2350bd', '#101c50'],
  performance: ['Speed', 'speed', '#e98a2b', '#a84d10', '#43170f'],
  privacy: ['Privacy', 'privacy', '#9270f4', '#5d3bc4', '#20114a'],
  maintenance: ['Fix it', 'fix', '#86b636', '#4a7118', '#182c0e'],
  safety: ['Safety Net', 'safety', '#2bb27a', '#0f6e4c', '#072a20'],
} as const;
export type Room = keyof typeof rooms;
export const rail = Object.keys(rooms) as Room[];
export function scene(room: Room) {
  const [, , light, base, edge] = rooms[room];
  return { '--light': light, '--base': base, '--edge': edge };
}
export const steps: Record<Section, string> = {
  cleanup: 'Finding files your apps made',
  storage: 'Measuring available space',
  apps: 'Sorting your apps',
  performance: 'Checking what’s busy',
  privacy: 'Checking browser caches',
  maintenance: 'Checking your workspace',
};
export function askCare(question: string): [Room, string?] | undefined {
  const text = question.toLowerCase();
  const routes: [RegExp, Room, string?][] = [
    [/undo|restore|recover|bring back|safety net/, 'safety'],
    [/tidy|sort downloads|organi[sz]e downloads/, 'storage', 'tidy'],
    [/eject|using (this |my )?(drive|file)|file.*locked|who.*open|drive.*busy/, 'performance', 'using'],
    [/project|build cache|cargo|python|models?|ai (workspace|tools)|cursor|windsurf/, 'cleanup', 'extra'],
    [/recent (list|files)|clear.*recent/, 'privacy', 'recent'],
    [/permissions?/, 'privacy', 'permissions'],
    [/archive|external (drive|disk)/, 'storage', 'archive'],
    [/shrink|compress/, 'storage', 'shrink'],
    [/migrat|new computer|move to/, 'storage', 'move'],
    [/what.*using|file.*busy/, 'performance', 'using'],
    [/sensitive|private documents/, 'privacy', 'sensitive'],
    [/install.*watch|watch.*install/, 'apps', 'watch'],
    [/duplicate|cop(y|ies)|similar|photo/, 'storage', 'copies'],
    [/login|log in|startup|sign in|starts? up/, 'apps', 'startup'],
    [/slow|freeze|hot|memory|lag|cpu|speed/, 'performance', 'processes'],
    [/share|location|metadata/, 'privacy', 'sharing'],
    [/privacy|browser|history|password/, 'privacy'],
    [/back ?up|migrat|new computer|family|help someone/, 'maintenance', 'family'],
    [/record|present|export|call|trip/, 'maintenance', 'ready'],
    [/screen|monitor|warning|broke|fix/, 'maintenance'],
    [/trash|recycle bin/, 'cleanup', 'trash'],
    [/cache|clean/, 'cleanup', 'review'],
    [/space|storage|drive|disk|full|room|large|download/, 'storage'],
    [/apps?|remove|install/, 'apps'],
  ];
  const match = routes.find(([re]) => re.test(text));
  return match ? [match[1], match[2]] : undefined;
}
export function appCount(data: Observations, kind: 'app' | 'startup' | 'background') {
  const sources = data.apps?.sources.filter((s) => s.kind === kind);
  return sources?.some((s) => s.state === 'checked' || s.entries.length)
    ? sources.reduce((n, s) => n + s.entries.length, 0)
    : null;
}
export function speed(data: Observations) {
  const cpu = data.performance?.entries.reduce<number | null>(
    (n, e) => (e.cpuPercent === null ? n : Math.max(n ?? 0, e.cpuPercent)),
    null,
  );
  return cpu == null ? 'Unknown' : cpu > 50 ? 'Busy' : data.performance?.partial ? 'Partial' : 'Comfortable';
}
export type Fact = [string, string, string, string];
export interface Hero {
  title: string;
  subtitle: string;
  facts: Fact[];
  cta: string;
  task: string;
}
const count = (n: number | null | undefined, word: string, rest: string, many?: string) =>
  n == null ? 'Could not check' : plural(n, word, many) + ' ' + rest;
export function hero(room: Room, data: Observations, amount: number, held: number | null, recents: number | null): Hero {
  const apps = appCount(data, 'app'),
    login = appCount(data, 'startup');
  const busy = speed(data);
  const top = data.performance?.entries
    .filter((e) => e.cpuPercent !== null)
    .sort((a, b) => (b.cpuPercent ?? 0) - (a.cpuPercent ?? 0))[0];
  const waiting = data.storage?.activeCount;
  const partial =
    !data.cleanup ||
    !data.privacy ||
    data.cleanup.limited ||
    data.privacy.limited ||
    [...data.cleanup.sources, ...data.privacy.sources].some((s) => !['Checked', 'Missing'].includes(s.status));
  switch (room) {
    case 'cleanup':
      return {
        title:
          amount >= 100_000_000
            ? bytes(amount) + ' to review'
            : partial
              ? 'Some places weren’t checked'
              : 'Nothing worth cleaning',
        subtitle: amount ? 'You choose what moves to Safety Net.' : 'Your files and unsaved work stay protected.',
        facts: [
          ['clean', 'App caches', count(data.cleanup?.items.length, 'file', 'found'), 'review'],
          ['privacy', 'Browser caches', count(data.privacy?.items.length, 'file', 'found'), 'review'],
          ['package', 'Trash', 'See what’s already there', 'trash'],
        ],
        cta: amount ? 'Review files' : 'See what was checked',
        task: 'review',
      };
    case 'apps':
      return {
        title: apps === null ? 'Some apps weren’t counted' : plural(apps, 'app') + ' found',
        subtitle: 'See what opens on its own and what belongs together.',
        facts: [
          ['apps', 'Opens at login', count(login, 'entry', 'found', 'entries'), 'startup'],
          ['gear', 'Background helpers', count(appCount(data, 'background'), 'entry', 'found', 'entries'), 'background'],
          ['package', 'Watch an installation', 'Compare before and after', 'watch'],
        ],
        cta: 'See my apps',
        task: 'app',
      };
    case 'performance':
      return {
        title:
          busy === 'Comfortable' ? 'Things look comfortable' : busy === 'Busy' ? 'Your computer is busy' : 'A partial picture',
        subtitle: !top
          ? 'There’s no clear cause for a slowdown.'
          : busy === 'Busy'
            ? (/virtualization/i.test(top.name) ? 'A virtual machine' : top.name) + ' was busiest in this sample.'
            : 'A short sample can miss a slowdown.',
        facts: [
          ['speed', 'Just now', count(data.performance?.entries.length, 'process', 'sampled', 'processes'), 'moments'],
          ['overview', 'QuireHut’s work', count(waiting, 'job', 'active'), 'speed'],
          ['gear', 'Activity', 'Compare readings over time', 'activity'],
        ],
        cta: 'See what’s busy',
        task: 'processes',
      };
    case 'privacy':
      return {
        title: recents ? 'You have recent files' : data.privacy ? 'Check before you share' : 'Privacy checks are incomplete',
        subtitle: 'Passwords and sign-ins stay where they are.',
        facts: [
          [
            'document',
            'Recent files',
            recents === null ? 'See what’s remembered' : plural(recents, 'file') + ' remembered',
            'recent',
          ],
          ['overview', 'Browsers', count(data.privacy?.items.length, 'cache file', 'found'), 'cache'],
          ['folder', 'Before you share', 'Find hidden details in a photo or PDF', 'sharing'],
        ],
        cta: 'Check a file before sharing',
        task: 'sharing',
      };
    case 'maintenance':
      return {
        title: data.maintenance?.lowSpace
          ? 'Space is running low'
          : data.maintenance?.highCpu
            ? 'Your computer is busy'
            : 'What can we help with?',
        subtitle: waiting ? plural(waiting, 'active job') + ' in QuireHut.' : 'Choose a problem for a guided check.',
        facts: [
          ['video', 'Get ready', 'Plan a call, recording or trip', 'ready'],
          ['space', 'Will it fit?', 'Check space for an export', 'space'],
          ['speed', 'Warnings', data.maintenance?.running ? 'On while QuireHut is open' : 'Review monitoring', 'monitor'],
        ],
        cta: 'Choose a problem',
        task: 'help',
      };
    case 'safety':
      return {
        title: held === null ? 'Check your Safety Net' : held ? bytes(held) + ' in Recovery' : 'No files held in Recovery',
        subtitle: 'Open Recovery to restore files or undo Downloads moves.',
        facts: [
          ['safety', 'Recovery', count(data.recovery?.batches.length, 'group', 'available'), 'recovery'],
          ['document', 'History', 'Recent changes and saved totals', 'history'],
          ['privacy', 'Always leave', 'Manage your exceptions', 'ignore'],
        ],
        cta: 'Open Recovery',
        task: 'recovery',
      };
    default:
      return {
        title: 'How’s your computer?',
        subtitle: 'One check looks at everything. You choose what changes.',
        facts: [
          ['clean', 'Finds space', 'Files your apps can make again', ''],
          ['speed', 'Explains slow moments', 'Which app is busy, in plain words', ''],
          ['safety', 'Keeps an undo', 'Bring things back when you need them', ''],
        ],
        cta: 'Check this computer',
        task: 'start',
      };
  }
}
