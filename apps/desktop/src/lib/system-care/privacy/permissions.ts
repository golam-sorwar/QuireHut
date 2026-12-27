export const permissions = [
  { id: 'folders', title: 'Your folders', icon: 'folder', features: 'Space Map, copies and large files' },
  { id: 'protected', title: 'Protected app data', icon: 'privacy', features: 'Hidden space, browsers and leftovers' },
  { id: 'drives', title: 'Other drives', icon: 'space', features: 'Space and folder sizes' },
  { id: 'removing', title: 'Removing apps', icon: 'apps', features: 'Apps and uninstallers' },
  { id: 'warnings', title: 'Notifications', icon: 'gear', features: 'Warnings and reminders' },
] as const;
export type Permission = (typeof permissions)[number]['id'];
export type Scope = 'folders' | 'protected';
export type Evidence = { id: string; status: string };
export const statusLabels = {
  allowed: 'Allowed',
  blocked: 'Not allowed',
  partial: 'Partly allowed',
  unknown: 'Asks when needed',
  missing: 'Not checked',
  unused: 'Not needed here',
};
type Status = keyof typeof statusLabels;
export function readings(scope: Scope, evidence: Evidence[]) {
  return (scope === 'protected' ? ['Protected'] : ['Desktop', 'Documents', 'Downloads']).map((name) => {
    const matches = evidence.filter((row) => row?.id === name.toLowerCase());
    const status = matches.length === 1 ? (matches[0]?.status ?? 'unknown') : 'unknown';
    return { name, status: valid(status) };
  });
}
function valid(value: string): Status {
  return value === 'allowed' || value === 'blocked' || value === 'partial' || value === 'missing' ? value : 'unknown';
}
export function statusFor(permission: Permission, platform: string | undefined, evidence: Evidence[], version?: string): Status {
  if (platform !== 'macos') {
    if (platform !== 'linux' && platform !== 'windows') return 'unknown';
    return permission === 'warnings' || permission === 'removing' ? 'unknown' : 'unused';
  }
  if (permission === 'removing' && version?.startsWith('12.')) return 'unused';
  if (permission !== 'protected' && permission !== 'folders') return 'unknown';
  const values = readings(permission, evidence).map((row) => row.status);
  if (values.every((status) => status === 'allowed')) return 'allowed';
  if (values.some((status) => status === 'partial' || status === 'allowed')) return 'partial';
  if (values.includes('blocked')) return 'blocked';
  return values.includes('missing') ? 'missing' : 'unknown';
}

export function explanation(permission: Permission, platform?: string) {
  const mac = platform === 'macos',
    win = platform === 'windows',
    linux = platform === 'linux';
  switch (permission) {
    case 'folders':
      return {
        why: 'Find large files, exact copies and used installers.',
        what: 'Names and sizes in your home folder, including Desktop, Documents and Downloads. App folders on connected drives.',
        without: 'Pick just one folder. The rest of Computer Care still works.',
        how: mac
          ? 'Your Mac may ask about each folder separately. Change access in Files and Folders.'
          : win
            ? 'If saving is blocked, choose another folder first. Check Controlled folder access in Windows Security → Virus & threat protection → Ransomware protection. Keep protection on.'
            : linux
              ? 'Open folders you own. Flatpak and Snap data can stay in your home folder.'
              : 'Choose a folder when needed. No wider permission is required.',
      };
    case 'protected':
      return {
        why: 'Explain hidden space and check browser caches and leftover app data.',
        what: mac
          ? 'Folder sizes for Mail, Messages, Trash, browsers and backups. This check never reads your conversations.'
          : 'App folders your account can already read.',
        without: 'Unmeasured space stays “Not identified”. You can still clean a browser in its own settings.',
        how: mac
          ? 'Your Mac may ask about app data. Full Disk Access is broader than this check. Remove it in Privacy settings.'
          : win
            ? 'If your protection blocks a file, leave it in place. Only an administrator can see some system files. Check Windows Storage for totals.'
            : linux
              ? 'Only an administrator can see some system folders. Manage Flatpak and Snap data in their own tools.'
              : 'Keep protected files with their owner.',
      };
    case 'drives':
      return {
        why: 'Measure what fills a drive you choose.',
        what: 'File and folder sizes on that drive.',
        without: 'Drive details may be missing. Your main drive still works.',
        how: mac
          ? 'Choose the drive in Finder. Change removable or network volume permissions in Files and Folders.'
          : 'Open the drive in your files app first. Pick just the folder you want to measure.',
      };
    case 'removing':
      return {
        why: 'Remove an app you choose.',
        what: 'The app and its removal method. Leftovers have a separate review.',
        without: mac ? 'Show the app in Finder and remove it yourself.' : 'Keep the app or use its own removal tool.',
        how: mac
          ? 'Approve only the selected app when macOS asks.'
          : win
            ? 'Windows may ask for permission when the program’s own uninstaller runs. Computer Care never asks for your password.'
            : linux
              ? 'Review the command in Apps and copy it if needed. Your package manager handles removal. Computer Care never runs the command.'
              : 'Your operating system controls removal.',
      };
    case 'warnings':
      return {
        why: 'Show reminders while you work.',
        what: 'Local checks such as remaining space. No access to other notifications.',
        without: 'You can still read warnings in QuireHut.',
        how: 'Choose QuireHut in your system’s Notifications settings to turn alerts on or off.',
      };
  }
}

export function macSteps(permission: Permission, release: string | undefined) {
  const [major = 0, minor = 0] = (release ?? '').split('.').map(Number);
  if (!major)
    return permission === 'warnings'
      ? 'Look for QuireHut in Notifications.'
      : 'Use your Mac’s privacy settings to review access for QuireHut.';
  const old = major === 12;
  const settings = old ? 'System Preferences → Security & Privacy → Privacy' : 'System Settings → Privacy & Security';
  if (permission === 'warnings') return (old ? 'System Preferences' : 'System Settings') + ' → Notifications → QuireHut.';
  if (permission === 'removing') return old ? 'Use Finder to remove the app.' : settings + ' → App Management → QuireHut.';
  if (permission !== 'protected') return settings + ' → Files and Folders → QuireHut. Change only the folders you need.';
  const location = settings + ' → Full Disk Access. ';
  return (
    location +
    (major > 27 || (major === 27 && minor >= 3)
      ? 'Use + to choose QuireHut. If folder selection is offered, allow only the folders you need. Leave other areas unmeasured.'
      : 'Turn on QuireHut if you want to allow this. If it is missing, use + to select it in Applications. Turn it off here to revoke access.')
  );
}
