import type { CareFolder } from '@/bindings/CareFolder';
import type { CareHiddenPlace } from '@/bindings/CareHiddenPlace';
import type { CareGroup } from '../sharedPlan';
import { coverage, unknownLabel } from './drive';
import { known } from './model';

export const answers = ['safe', 'choice', 'app', 'leave'] as const;
export type Answer = (typeof answers)[number];
export type Action = 'leave' | 'folder' | 'settings' | 'project' | 'linux' | 'apps' | 'review' | 'large' | 'systemApp';
type Advice = [Answer, string, string, string, string, Action?, string?];
// A category explains a measurement. It cannot confer permission to move a file.
const advice: Record<string, Advice> = {
  cache: [
    'app',
    'clean',
    'Local copies that help apps open faster.',
    'An app may take longer to open next time.',
    'Apps make new copies as needed. Use the app’s storage controls.',
    'apps',
    'Review apps',
  ],
  temporary: [
    'app',
    'clean',
    'Temporary working files.',
    'Open apps may still need them.',
    'Apps can create more. Close your work before checking.',
    'apps',
    'Review apps',
  ],
  build: [
    'choice',
    'code',
    'Files made while building apps.',
    'Your next build can take longer.',
    'A build can recreate its output. Check your project first.',
    'project',
    'Check a project',
  ],
  packages: [
    'choice',
    'package',
    'Downloaded software packages.',
    'An offline installation may stop working.',
    'Use the package manager to review downloads. Offline work may need them.',
    'project',
    'Review developer tools',
  ],
  logs: [
    'choice',
    'document',
    'Records that can help explain a crash.',
    'You lose this evidence for support.',
    'New records may appear. Old details are gone.',
    'folder',
    'Show logs',
  ],
  attachments: [
    'app',
    'document',
    'Local copies of attachments opened in Mail.',
    'An attachment may be available only here.',
    'Check the original message before making changes.',
    'systemApp',
    'Open Mail',
  ],
  backups: [
    'choice',
    'folder',
    'A saved copy of a phone or tablet.',
    'You can no longer restore the device from this copy.',
    'No. Check for a newer backup first.',
    'folder',
    'Open backups',
  ],
  simulators: [
    'choice',
    'apps',
    'Test devices and their apps.',
    'Test data on the device may be lost.',
    'The device software can be downloaded again. Use Xcode → Devices and Simulators.',
    'folder',
    'Show simulators',
  ],
  android: [
    'choice',
    'apps',
    'Android tools and test devices.',
    'Projects and test devices may stop working.',
    'Use Device Manager in Android Studio to review downloads.',
    'folder',
    'Show Android tools',
  ],
  models: [
    'choice',
    'package',
    'Models stored on this device.',
    'Local tools may stop working offline.',
    'A download may be needed. Check the model list in its app.',
    'folder',
    'Show models',
  ],
  languages: [
    'choice',
    'code',
    'Versions of programming tools used by projects.',
    'Projects that depend on a version may stop working.',
    'Reinstall the matching version using its manager.',
    'folder',
    'Show versions',
  ],
  extensions: [
    'choice',
    'code',
    'Plug-ins used by your editor.',
    'Some project features may stop working.',
    'Use the editor’s extensions list to reinstall them.',
    'folder',
    'Show extensions',
  ],
  projects: [
    'choice',
    'code',
    'Hidden files that belong to a project.',
    'Source files and local changes can be irreplaceable.',
    'Only verified build output can be made again.',
    'project',
    'Review project files',
  ],
  history: [
    'leave',
    'safety',
    'Saved versions and history in a project.',
    'You could lose changes that exist only here.',
    'No. Keep the history with the project.',
  ],
  installer: [
    'choice',
    'package',
    'A downloaded system installer.',
    'You lose this offline installer.',
    'It may be available for download again.',
    'folder',
    'Show installer',
  ],
  docker: [
    'app',
    'code',
    'Local images, containers and volumes.',
    'Removing the disk file can erase everything inside.',
    'Open Docker Desktop to review unused images. Volumes may be unique.',
    'apps',
    'Find Docker',
  ],
  vm: [
    'app',
    'apps',
    'A complete computer stored in a file.',
    'Its documents and settings can be lost.',
    'Only a backup can bring them back. Use its virtual machine manager.',
    'apps',
    'Find its app',
  ],
  wsl: [
    'app',
    'code',
    'Linux distributions running on Windows.',
    'Removing their disk files can erase Linux documents.',
    'Restore from an export or backup. Manage each distribution in Windows.',
    'settings',
    'Open Windows Storage',
  ],
  messages: [
    'app',
    'photo',
    'Pictures and files in Messages.',
    'Deleting them in Messages may remove them from your phone too.',
    'No reliable replacement. Save anything important first.',
    'systemApp',
    'Open Messages',
  ],
  mail: [
    'app',
    'document',
    'Mailboxes and their attachments.',
    'Deleting synced mail may remove it everywhere.',
    'Local mail may be unique. Use Mail to review messages.',
    'systemApp',
    'Open Mail',
  ],
  photos: [
    'app',
    'photo',
    'Your photo library and edited pictures.',
    'Changes in Photos can affect every synced device.',
    'Keep a backup before reviewing large videos or copies.',
    'systemApp',
    'Open Photos',
  ],
  media: [
    'app',
    'video',
    'Music, films or shows saved for offline use.',
    'They may no longer play offline.',
    'Available titles can be downloaded again in the same app.',
    'apps',
    'Find its app',
  ],
  chat: [
    'app',
    'apps',
    'Chat history and meeting downloads.',
    'Local conversations or recordings could disappear.',
    'Only synced items may return. Check storage inside the app.',
    'apps',
    'Find its app',
  ],
  office: [
    'app',
    'apps',
    'Data shared by productivity apps.',
    'Unsaved drafts or offline changes may be lost.',
    'Check the app’s storage and sync settings first.',
    'apps',
    'Find its app',
  ],
  notes: [
    'app',
    'document',
    'Notes and their attachments.',
    'Deleting a note may remove it from other devices.',
    'Unsynced notes can be unique. Review them in Notes.',
    'systemApp',
    'Open Notes',
  ],
  appData: [
    'app',
    'apps',
    'Private settings and files used by an app.',
    'Removing them by hand can lose work or sign you out.',
    'Use the app’s own storage settings. Only synced data may return.',
    'apps',
    'Review apps',
  ],
  flatpak: [
    'app',
    'package',
    'Shared software used by Flatpak apps.',
    'Other apps may depend on it.',
    'Use Flatpak to check the installed runtimes.',
    'linux',
    'See system checks',
  ],
  snap: [
    'app',
    'package',
    'Installed Snap versions.',
    'Removing a previous version can prevent a rollback.',
    'Only versions still offered can be installed again.',
    'linux',
    'See system checks',
  ],
  sound: [
    'app',
    'apps',
    'Sound libraries, instruments and plug-ins used by music apps.',
    'A project may stop playing a sound or effect it depends on.',
    'Some libraries can be downloaded again. Keep custom sounds and check the music app’s library manager.',
    'apps',
    'Find the music app',
  ],
  phoneUpdates: [
    'choice',
    'package',
    'Downloaded iPhone or iPad software updates.',
    'An update or restore in progress might fail.',
    'You may need to download the update again. Check that the device has finished updating first.',
    'leave',
    'Keep for now',
  ],
  windowsInstaller: [
    'leave',
    'gear',
    'Installer files Windows keeps for installed programs.',
    'Removing these files can stop updates, repairs or uninstalls.',
    'Windows may need the original installer. Leave these files in place.',
    'settings',
    'Open Windows Storage',
  ],
  windowsOld: [
    'choice',
    'folder',
    'Files from an earlier Windows installation.',
    'You lose the option to go back to that installation.',
    'No. Check your files before reviewing Temporary files in Settings.',
    'settings',
    'Open Windows Storage',
  ],
  system: [
    'leave',
    'gear',
    'Files needed by the operating system.',
    'The computer may stop working.',
    'The system manages these files and updates.',
  ],
  memory: [
    'leave',
    'speed',
    'Working memory or a sleep image stored on disk.',
    'The computer may lose its current state.',
    'The system adjusts these files as needed.',
  ],
  systemTemp: [
    'leave',
    'gear',
    'Working files used by system services.',
    'Removing them can interrupt current work.',
    'The system clears some automatically. A restart can help.',
  ],
  search: [
    'leave',
    'gear',
    'An index that speeds up search.',
    'Search results may be incomplete.',
    'The system can rebuild the index.',
  ],
  appleAssets: [
    'leave',
    'apps',
    'Models and wallpapers managed by macOS.',
    'Some features or backgrounds may disappear.',
    'macOS manages downloads. Check Wallpaper in System Settings.',
  ],
  updates: [
    'leave',
    'gear',
    'Update and recovery files.',
    'Removing these can prevent repair or recovery.',
    'Your operating system manages these files.',
    'settings',
    'Open Windows Storage',
  ],
  linuxSystem: [
    'leave',
    'gear',
    'System packages, boot files or logs.',
    'Removing them by hand could stop your system from starting.',
    'Your package manager handles these files.',
    'linux',
    'See system checks',
  ],
  other: [
    'leave',
    'folder',
    'Hidden data without a confirmed owner.',
    'It could include settings or the only copy of your work.',
    'We cannot tell. Leave these files in place.',
  ],
  unknown: [
    'leave',
    'package',
    'Used space outside the measured folders.',
    'This may include snapshots, reserved space and other accounts.',
    'A small difference is normal. No files are suggested here.',
  ],
  visible: [
    'choice',
    'folder',
    'Files measured in this part of your drive.',
    'You may lose an original if you remove it.',
    'Only a separate copy can bring it back.',
    'large',
    'Review large files',
  ],
};
const scripts = new Set(['codeCache', 'codiumCache', 'cursorCache', 'windsurfCache']);
export interface Place extends CareHiddenPlace {
  key: string;
  answer: Answer;
  icon: string;
  what: string;
  effect: string;
  returns: string;
  action: Action;
  button: string;
  review?: { ids: string[]; bytes: number };
}

function matchesArea(row: CareHiddenPlace, g: CareGroup) {
  if (g.area !== row.kind + '|' + row.category || g.safety === 'Protected') return false;
  if (scripts.has(row.kind))
    return (
      g.reviewGroup === 'cache' &&
      g.kind === 'cleanup' &&
      g.safety === 'Rebuilds itself' &&
      row.category === 'App caches' &&
      g.count === row.files &&
      g.bytes === row.logical
    );
  if (g.reviewGroup === 'packages') return g.kind === 'cleanup' || g.kind === 'folders';
  if (row.kind !== 'cache') return false;
  return (g.reviewGroup === 'browser' && g.kind === 'privacy') || (g.reviewGroup === 'cache' && g.kind === 'cleanup');
}

function matchingReview(row: CareHiddenPlace, groups: CareGroup[]) {
  if (!scripts.has(row.kind) && row.kind !== 'cache' && row.kind !== 'packages') return;
  if (![row.files, row.logical, row.allocated].every((n) => known(n) && n > 0)) return;
  const ids = new Set<string>();
  let bytes = 0;
  for (const g of groups) {
    if (!matchesArea(row, g)) continue;
    if (!g.key || !g.count || g.ids.length !== g.count || !known(g.bytes) || !g.bytes) return;
    for (const id of g.ids) {
      if (!id || ids.has(id)) return;
      ids.add(id);
    }
    bytes += g.bytes;
  }
  // The map measures blocks. Compare file sizes only with the logical total.
  if (bytes && bytes <= row.logical && ids.size <= row.files) return { ids: [...ids], bytes };
}

export function describe(row: CareHiddenPlace, groups: CareGroup[], platform: string): Place {
  const script = scripts.has(row.kind);
  const review = matchingReview(row, groups);
  const base = Object.hasOwn(advice, row.kind) ? advice[row.kind] : undefined;
  let [answer, icon, what, effect, returns, action = 'leave', button = 'OK, leave it'] =
    (script ? advice.cache : base) ?? advice.other!;
  if (review) {
    answer = script ? 'safe' : 'choice';
    if (script) {
      what = 'Old compiled scripts checked separately for cleanup.';
      effect = 'The editor may start more slowly once.';
      returns = 'Yes. The editor recreates these files.';
    }
    action = 'review';
    button = row.kind === 'packages' ? 'Review package downloads' : 'Review caches';
  }
  if ((action === 'settings' && platform !== 'windows') || (action === 'linux' && platform !== 'linux')) {
    action = 'leave';
    answer = 'leave';
    button = 'OK, leave it';
  }
  if (
    action === 'folder' &&
    (!row.folder?.trim() ||
      row.folder.split('/').some((part) => !part || part === '..' || part === '.' || part.includes('\\') || part.includes(':')))
  ) {
    action = 'leave';
    button = 'Keep for now';
  }
  if (action === 'systemApp' && platform !== 'macos') {
    action = 'apps';
    button = 'Review apps';
  }
  if (row.kind === 'backups' && platform === 'macos' && action === 'folder') button = 'Open backups in Finder';
  return {
    ...row,
    name: ['cache', 'packages', 'models'].includes(row.kind) && row.category !== 'App data' ? row.category : row.name,
    key: row.kind + '|' + row.category,
    answer,
    icon,
    what,
    effect,
    returns,
    action,
    button,
    review,
  };
}
export function hiddenAmount(drive?: CareFolder | null) {
  const chart = coverage(drive ?? null);
  const hidden = drive?.space?.hidden;
  if (!hidden || !chart?.reliable) return 0;
  // This is an overlay of map areas, not additional usage. Reject a stale
  // or inconsistent breakdown instead of calculating savings from it.
  const available = new Map(drive?.rows.map((row) => [row.name, row.allocated]));
  const keys = new Set<string>();
  let total = 0;
  for (const row of hidden) {
    const key = row.kind + '|' + row.category;
    const owner = available.get(row.category);
    if (
      !row.kind ||
      row.kind === 'unknown' ||
      row.kind === 'visible' ||
      keys.has(key) ||
      owner === undefined ||
      !known(owner) ||
      !known(row.allocated) ||
      row.allocated > owner ||
      !known(row.logical) ||
      !known(row.files) ||
      row.files === 0
    )
      return 0;
    keys.add(key);
    available.set(row.category, owner - row.allocated);
    total += row.allocated;
  }
  const visible = drive?.space?.visible;
  if (visible !== undefined && (!known(visible) || total + visible !== chart.identified)) return 0;
  return total <= chart.identified ? total : 0;
}
export function hiddenHeadline(drive?: CareFolder | null) {
  const total = hiddenAmount(drive);
  const used = coverage(drive ?? null)?.used;
  return used && (total > used * 0.1 || total > 20e9) ? total : 0;
}
export function places(drive: CareFolder | null, groups: CareGroup[], platform: string) {
  const chart = coverage(drive);
  const rows: CareHiddenPlace[] =
    chart?.reliable && hiddenAmount(drive)
      ? [...(drive?.space?.hidden ?? [])].filter((r) => r.allocated > 0).sort((a, b) => b.allocated - a.allocated)
      : [];
  if (chart?.unknown)
    rows.push({ kind: 'unknown', category: unknownLabel, name: unknownLabel, allocated: chart.unknown, logical: 0, files: 0 });
  return rows.map((row) => describe(row, groups, platform));
}
export function towardHiddenGoal(rows: Place[], remaining: number) {
  const order = { safe: 0, app: 1, choice: 2, leave: 3 };
  return rows
    .filter((r) => remaining > 0 && r.answer !== 'leave' && r.allocated > 0)
    .sort(
      (a, b) =>
        order[a.answer] - order[b.answer] || b.allocated - a.allocated || (a.modified ?? Infinity) - (b.modified ?? Infinity),
    );
}
