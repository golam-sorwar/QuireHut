import type { AppsInventory } from '@/bindings/AppsInventory';
import type { AppObservation } from '@/bindings/AppObservation';
import type { AppLocation } from '@/bindings/AppLocation';
import type { CareFolder } from '@/bindings/CareFolder';
import { bytes } from '@/lib/format';
import { appIdentity, builtIn, sourceGap } from './summary';

export const answers = { look: 'Worth a look', fine: 'Fine', managed: 'Managed' } as const;
export type Answer = keyof typeof answers;
export type Action = 'startup' | 'show' | 'compare' | 'settings' | 'privacy' | 'trash' | 'hidden' | 'steps' | 'apps' | 'entry';
export interface SceneItem {
  key: string;
  name: string;
  reason: string;
  answer?: Answer;
  icon: string;
  artwork?: string;
  reveal?: string;
  what: string;
  owner: string;
  effect: string;
  button: string;
  action: Action;
  steps?: string[];
  entry?: AppObservation;
}

type Evidence = { item: AppObservation; source: AppLocation };
const label = (s: string) => s.toLowerCase().trim();
const unknown = 'We don’t know who made this.';
function setting(platform: string) {
  return platform === 'windows' ? 'Open Startup apps' : platform === 'linux' ? 'Open autostart folder' : 'Open Login Items';
}
const guide = (
  key: string,
  name: string,
  icon: string,
  what: string,
  owner: string,
  effect: string,
  steps: string[],
): SceneItem => ({
  key,
  name,
  reason: 'Check in its settings',
  icon,
  what,
  owner,
  effect,
  steps,
  button: 'Show me how',
  action: 'steps',
});

// Use declared ownership only. Similar names and the existence of a startup
// entry never establish an owner, a policy, or whether the app is running.
export function assess(apps?: AppsInventory | null, platform = ''): SceneItem[] {
  const sources = apps?.sources ?? [];
  const places = sources.filter((s) => s.kind === 'app');
  const complete = places.some((s) => s.state === 'checked') && !places.some(sourceGap);
  const owners = new Map<string, Evidence[]>();
  const groups = new Map<string, Evidence[]>();
  const findings: SceneItem[] = [];
  for (const source of places)
    for (const item of source.entries) {
      if (!item.name || item.category === 'helper') continue;
      const name = label(item.name);
      const entries = owners.get(name) ?? [];
      entries.push({ source, item });
      owners.set(name, entries);
      if (builtIn(item, source) || item.origin === 'App link') continue;
      const id = appIdentity(item);
      const matches = groups.get(id) ?? [];
      matches.push({ source, item });
      groups.set(id, matches);
    }
  for (const [id, items] of groups) {
    const first = items[0]!.item;
    const name = first.name!;
    const common = { name, artwork: first.token, owner: first.publisher || name, answer: 'look' as const };
    const locations = new Set(items.map(({ item }) => item.revealToken).filter(Boolean));
    const versions = new Set(items.map(({ item }) => item.version).filter(Boolean));
    if (locations.size > 1 || versions.size > 1) {
      findings.push({
        ...common,
        key: 'copies-' + id,
        reason: 'Multiple entries',
        icon: 'apps',
        action: 'compare',
        button: 'Compare them',
        what: 'More than one location or version is registered. Two entries can point to the same program.',
        effect: 'Choosing the wrong copy could break a shortcut. Compare the entries before making a change.',
        steps: items.map(({ source, item }) =>
          [
            source.label,
            source.account ? 'This account' : 'On this computer',
            item.version && 'v' + item.version,
            item.sizeBytes && bytes(item.sizeBytes),
          ]
            .filter(Boolean)
            .join(' · '),
        ),
      });
    }
    const intel = items.find((r) => r.item.architecture === 'Intel');
    if (intel)
      findings.push({
        ...common,
        key: 'intel-' + id,
        reason: 'Intel only',
        icon: 'gear',
        action: 'steps',
        button: 'Look for an update',
        what: 'This version was built for Intel Macs. It may stop opening on Apple silicon when translation support ends.',
        effect: 'Keep this version until you know a replacement opens your files.',
        steps: [
          intel.item.origin === 'App Store'
            ? 'Open the App Store and choose Updates.'
            : 'Open the app and choose Check for Updates from its menu.',
          'Look for a Universal or Apple silicon version from the same maker.',
        ],
      });
    const unusual = items.find(
      (r) => ['Downloads', 'Desktop', 'Connected drive'].includes(r.source.label) && r.item.category !== 'system',
    );
    if (unusual) {
      const { item, source } = unusual;
      findings.push({
        ...common,
        artwork: item.token,
        key: 'place-' + id,
        reason: source.label,
        icon: 'folder',
        action: item.revealToken ? 'show' : 'steps',
        reveal: item.revealToken,
        button: item.revealToken ? (platform === 'macos' ? 'Show in Finder' : 'Show app folder') : 'Show me how',
        what: 'This app or launcher was found in ' + source.label + '. It may be intentional.',
        effect: 'Moving it or disconnecting its drive may stop the app or a shortcut from working.',
        steps: ['Check its location in your file manager. Use the maker’s installation instructions if you want to move it.'],
      });
    }
  }
  for (const source of sources) {
    if (source.kind === 'data' || source.label === 'Services and drivers') continue;
    for (const item of source.entries) {
      if (!item.name || (source.kind === 'app' && item.category !== 'helper')) continue;
      const ownerName = item.owner?.split('.app/Contents/')[0]?.replace(/\.app$/i, '');
      const matches = ownerName ? owners.get(label(ownerName)) : undefined;
      const app = matches?.length === 1 ? matches[0] : undefined;
      const embedded = source.label === 'Login items inside apps' || !!item.owner?.includes('.app/Contents/');
      const off = item.login === 'disabled' || item.login === 'hidden';
      const system = item.category === 'system' || (app && builtIn(app.item, app.source));
      const missing = !!ownerName && !embedded && !matches && complete && !sourceGap(source) && source.state === 'checked';
      const answer = system ? 'managed' : app ? 'fine' : missing ? 'look' : undefined;
      const state = item.login === 'enabled' ? 'On' : off ? 'Off or hidden' : 'Switch unknown';
      const startup = source.kind === 'startup';
      const button =
        source.label === 'Scheduled logons' || source.kind === 'background' || source.kind === 'app'
          ? 'Show entry'
          : setting(platform);
      findings.push({
        key: 'helper-' + findings.length,
        name: item.name,
        icon: startup ? 'speed' : 'gear',
        answer,
        entry: item,
        reason: missing ? 'Owner not found' : source.label + ' · ' + state,
        artwork: app?.item.token,
        what: missing
          ? 'The named app wasn’t found in the checked places. It may have moved. Check the original installer before removing any helper.'
          : embedded
            ? 'A helper included in an app. Its presence does not mean it starts automatically.'
            : source.label === 'Scheduled logons'
              ? 'A scheduled task with a sign-in trigger. It may have other conditions.'
              : startup
                ? 'An entry that can start a program when you sign in.'
                : 'A helper or background registration. This does not show whether it is running.',
        owner: system
          ? 'Part of the operating system' + (app ? ' · ' + app.item.name : '')
          : app
            ? app.item.name!
            : ownerName
              ? 'Listed owner · ' + ownerName + '. We couldn’t verify the installation.'
              : unknown,
        effect: system
          ? 'Leave it in place. System features may depend on it.'
          : off
            ? 'This entry is already marked off or hidden. Other launch methods can remain.'
            : 'Updates, sync or notifications may stop. Check the owner before changing anything.',
        action: button === 'Show entry' ? 'entry' : 'startup',
        button,
      });
    }
  }
  return findings;
}

export function behindCount(apps?: AppsInventory | null) {
  return assess(apps).filter((item) => item.answer === 'look').length;
}

export function guides(platform: string, apps?: AppsInventory | null, drive?: CareFolder | null) {
  const mac = platform === 'macos',
    win = platform === 'windows';
  const trash = win ? 'Recycle Bin' : 'Trash';
  const rows: SceneItem[] = [
    {
      key: 'trash',
      name: trash,
      reason: 'Review deleted files',
      icon: 'package',
      what: 'Files can still use storage after you remove them. Other drives may have their own trash.',
      owner: 'Your account. No deleted files were opened.',
      effect: 'Emptying it can permanently remove files. Restore anything you need first.',
      button: 'Open ' + trash,
      action: 'trash',
    },
    {
      key: 'access',
      name: 'Camera, microphone and files',
      reason: 'Review system permissions',
      icon: 'privacy',
      what: 'The complete access list is available only in the system or app settings.',
      owner: 'Check each app in its own permission list.',
      effect: 'An app may ask again when it needs that feature.',
      action: mac || win ? 'privacy' : 'settings',
      button: mac ? 'Open Privacy & Security' : win ? 'Open privacy settings' : 'Review permissions',
    },
  ];
  if (mac) {
    rows.push(
      guide(
        'deleted',
        'Recently Deleted',
        'photo',
        'Photos, Notes and Messages have separate recovery areas. Their contents were not checked.',
        'Your own apps and synced accounts.',
        'Permanent removal may also affect synced devices.',
        ['Open Photos or Notes and choose Recently Deleted in the sidebar.', 'In Messages, choose View → Recently Deleted.'],
      ),
    );
    rows.push(
      guide(
        'management',
        'Device Management',
        'safety',
        'Profiles can set policies. This check cannot tell whether a profile is installed.',
        'Check your organization’s name in System Settings.',
        'Removing a profile can disconnect work accounts or networks.',
        ['Search System Settings for Device Management. Ask your administrator before changing a profile.'],
      ),
    );
    rows.push(
      guide(
        'relocated',
        'Relocated files',
        'folder',
        'A system migration can leave older files in a shared folder. These folders were not checked.',
        'Only review files you own. Other accounts may need theirs.',
        'Removing the only remaining copy can lose old settings and work.',
        [
          'In Finder, choose Go → Go to Folder and enter /Users/Shared.',
          'Look for Relocated Items. Check your backup before changing anything.',
        ],
      ),
    );
    rows.push(
      guide(
        'audio',
        'Sound libraries and plug-ins',
        'gear',
        'Music apps may keep downloaded instruments and effects. The contents were not checked.',
        'Check the library manager in your music app.',
        'Older projects may need the same instruments to play correctly.',
        ['Open the music app’s sound library manager.', 'Confirm that existing projects still have the sounds they need.'],
      ),
    );
    rows.push({
      ...guide(
        'addons',
        'System extensions',
        'gear',
        'Extensions can add audio, sharing or network features. Their status was not read.',
        'Review the developer in System Settings.',
        'A feature or device may stop working.',
        [],
      ),
      action: 'startup',
      button: 'Open Login Items',
    });
  }
  const visibleApps = apps?.sources.filter((s) => s.kind === 'app').flatMap((s) => s.entries) ?? [];
  const browsers = visibleApps.filter(
    (a) => a.name && /^(safari|firefox|google chrome|chromium|microsoft edge|brave browser|vivaldi|opera)$/i.test(a.name),
  );
  const names = [...new Set(browsers.map((a) => a.name!))];
  rows.push(
    guide(
      'extensions',
      'Browser extensions',
      'privacy',
      'Only the browser can confirm which extensions are active in each profile.',
      names.length ? 'Browsers seen · ' + names.slice(0, 5).join(', ') : 'Your browser profile. Extensions were not read.',
      'Some sites may lose a feature.',
      [
        'Open your browser menu → Extensions or Add-ons. In Safari, use Settings → Extensions.',
        'Check site access for each extension before changing it.',
      ],
    ),
  );
  const cloud = visibleApps.find(
    (a) => a.name && /^(onedrive|microsoft onedrive|dropbox|google drive|icloud drive)$/i.test(a.name),
  );
  rows.push(
    guide(
      'cloud',
      'Cloud storage',
      'folder',
      drive?.space?.cloud
        ? drive.space.cloud + ' cloud entries were skipped. Upload status is unknown.'
        : 'The sync app alone can confirm what has finished uploading.',
      cloud?.name || 'Check the provider shown in your file manager.',
      'Files kept only in the cloud need a connection to open.',
      [
        'Check the sync app for pending changes, conflicts or upload errors.',
        'Wait for the provider to confirm the file is fully uploaded. Never delete the original to save local space.',
      ],
    ),
  );
  for (const p of drive?.space?.hidden ?? []) {
    if (!['languages', 'packages', 'extensions', 'updates', 'installer', 'backups', 'media'].includes(p.kind) || !p.allocated)
      continue;
    rows.push({
      key: 'space-' + rows.length,
      name: p.name,
      reason: bytes(p.allocated) + ' · Hidden space',
      icon: 'folder',
      what: 'Measured files in ' + p.category + '.',
      owner: 'Review the recorded location in Hidden space.',
      effect: 'Removing files can affect projects, devices or updates.',
      button: 'See hidden space',
      action: 'hidden',
    });
  }
  if (win)
    rows.push({
      ...guide(
        'installer',
        'Windows Installer',
        'gear',
        'Windows keeps installation files for future repairs. Size was not checked here.',
        'Windows',
        'Leave this folder alone. Updates and repairs can fail without it.',
        ['Manage installed programs in Settings → Apps → Installed apps.'],
      ),
      reason: 'System feature',
      button: 'Open Installed apps',
      action: 'apps',
    });
  if (platform === 'linux')
    rows.push(
      guide(
        'kernel',
        'Installed kernels',
        'gear',
        'Your distribution controls kernel versions. Installed versions have not been checked here.',
        'Your distribution’s package manager.',
        'Removing a needed kernel can prevent startup.',
        [
          'To see the active kernel, run uname -r.',
          'Use your distribution’s update manager to review older versions. Keep a working fallback.',
        ],
      ),
    );
  return rows;
}
