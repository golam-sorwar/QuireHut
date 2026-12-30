import { appSummary, sourceGap } from './apps/summary';
import { speedVerdict, programCount } from './performance/accuracy';
import { browserCheck } from './coverage';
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
    [
      /hidden (files|folders|space|places)|system data|where did (my |the )?space go|why is my (mac|computer|pc|drive) full/,
      'storage',
      'hidden',
    ],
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
    [/behind the scenes|hidden apps|background helpers/, 'apps', 'behind'],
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
  if (!sources?.some((s) => s.state === 'checked' || s.entries.length)) return null;
  const facts = appSummary(data.apps);
  const number = kind === 'app' ? facts.apps : kind === 'startup' ? facts.startup : facts.background;
  return !number && sources.some(sourceGap) ? null : number;
}
export function appLabel(data: Observations, kind: 'app' | 'startup' | 'background' = 'app') {
  const count = appCount(data, kind);
  if (count === null) return 'Not fully checked';
  const gap = data.apps?.sources.some((s) => s.kind === kind && sourceGap(s));
  return (gap ? 'At least ' : '') + (kind === 'app' ? plural(count, 'app') : plural(count, 'entry', 'entries'));
}
export function speed(data: Observations) {
  return speedVerdict(data.performance, !!data.storage?.activeCount).label;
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
  const stats = appSummary(data.apps);
  const busy = speedVerdict(data.performance, !!data.storage?.activeCount);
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
          amount > 0
            ? amount < 1_000_000
              ? 'Small files to review'
              : (partial ? 'At least ' : '') + bytes(amount) + ' to review'
            : partial
              ? 'Some places weren’t checked'
              : 'No eligible files in this check',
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
        title: appLabel(data),
        subtitle:
          [
            stats.system ? plural(stats.system, 'built-in app') + ' listed separately' : '',
            stats.appGaps ? plural(stats.appGaps, 'place') + ' not fully checked' : '',
          ]
            .filter(Boolean)
            .join(' · ') || 'See what belongs together.',
        facts: [
          ['apps', 'Login items', appLabel(data, 'startup'), 'startup'],
          ['gear', 'Background helpers', appLabel(data, 'background'), 'background'],
          ['package', 'Watch an installation', 'Compare before and after', 'watch'],
        ],
        cta: 'See my apps',
        task: 'app',
      };
    case 'performance':
      return {
        title: busy.label === 'Checking' ? 'Checking activity…' : busy.label === 'Unknown' ? 'No reliable reading' : busy.label,
        subtitle: busy.detail,
        facts: [
          ['speed', 'Just now', count(programCount(data.performance), 'program', 'sampled'), 'moments'],
          ['overview', 'QuireHut’s work', count(waiting, 'job', 'active'), 'speed'],
          ['gear', 'Activity', 'Compare readings over time', 'activity'],
        ],
        cta: 'Running apps',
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
          ['overview', 'Browsers', browserCheck(data.privacy), 'cache'],
          ['folder', 'Before you share', 'Find hidden details in a photo or PDF', 'sharing'],
        ],
        cta: 'Check a file before sharing',
        task: 'sharing',
      };
    case 'maintenance':
      return {
        title: data.maintenance?.lowSpace
          ? 'Space is running low'
          : data.maintenance?.homeLowSpace
            ? 'Your home drive is low on space'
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
