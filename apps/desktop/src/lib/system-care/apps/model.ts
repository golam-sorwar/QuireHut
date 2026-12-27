import type { SystemCareSnapshot } from '../contract';

type Trigger = 'boot' | 'sign-in' | 'restore' | 'file' | 'protocol' | 'app' | 'scheduled';
interface Launch {
  ref: string;
  trigger: Trigger;
  /** Only supplied for a verified projection, e.g. a service generated from an XDG entry. */
  generatedFrom?: string;
}

export interface Installation {
  ref: string;
  name: string;
  version: string | null;
  source: string | null;
  scope: string | null;
  state:
    'running' | 'installed' | 'absent' | 'staged' | 'registered' | 'shortcut' | 'disconnected' | 'denied' | 'stale' | 'unknown';
  helpers: readonly { ref: string; link: 'required' | 'permitted' | 'unknown'; instance?: string }[] | null;
  launches: readonly Launch[] | null;
  provider?: { uploadsComplete: boolean | null; offlineCopy: boolean | null };
}

function identity(app: Installation) {
  return JSON.stringify([app.ref, app.source, app.version, app.scope]);
}

function routes(launches: Installation['launches']) {
  if (!launches) return null;
  const origins = new Map(launches.filter((l) => !l.generatedFrom).map((l) => [l.ref, l.trigger]));
  const groups = new Map<string, Launch[]>();
  for (const launch of launches) {
    const source = launch.generatedFrom;
    const origin = source && origins.get(source) === launch.trigger ? source : launch.ref;
    const key = JSON.stringify([origin, launch.trigger]);
    const entries = groups.get(key) ?? [];
    entries.push(launch);
    groups.set(key, entries);
  }
  return [...groups.values()];
}

/** Receives a single review's observations. A name match, shortcut or package file cannot establish ownership. */
export function reviewInstallations(apps: readonly Installation[]) {
  const required = new Map<string, Set<string>>();
  const unresolved = new Set<string>();
  for (const app of apps) {
    if (app.state === 'absent') continue;
    for (const helper of app.helpers ?? []) {
      if (helper.link !== 'required' || (app.state !== 'installed' && app.state !== 'running')) {
        unresolved.add(helper.ref);
        continue;
      }
      const owners = required.get(helper.ref) ?? new Set<string>();
      owners.add(identity(app));
      required.set(helper.ref, owners);
    }
  }

  return apps.map((app) => {
    const key = identity(app);
    const helpers =
      app.helpers?.map(({ ref }) => {
        const owners = required.get(ref);
        const usedElsewhere = owners && (owners.size > 1 || !owners.has(key));
        return {
          ref,
          requiredBy: [...(owners ?? [])],
          blocker: usedElsewhere ? 'shared' : unresolved.has(ref) || !owners ? 'unknown' : 'required',
        };
      }) ?? null;
    const instances =
      app.state === 'running' || app.state === 'installed'
        ? app.helpers?.flatMap(({ ref, link, instance }) => (link === 'required' && instance ? [{ ref, instance }] : []))
        : undefined;
    return {
      key,
      app,
      instances: instances ?? null,
      installed: app.state === 'installed' ? true : app.state === 'absent' ? false : null,
      helpers,
      routes: app.state === 'stale' || app.state === 'denied' ? null : routes(app.launches),
      checkProvider: !!app.provider && (app.provider.uploadsComplete !== true || app.provider.offlineCopy !== true),
    };
  });
}

/** The live source establishes one running copy and an aggregate setting for this account.
 * Its package, installation scope and launch cause cannot be inferred from that process. */
export function currentApp(snapshot: Pick<SystemCareSnapshot, 'version' | 'platform' | 'mailAutoStart'>) {
  const count = snapshot.mailAutoStart;
  const projects = count !== null && Number.isSafeInteger(count) && count >= 0 ? count : null;
  const [record] = reviewInstallations([
    {
      ref: 'current',
      name: 'QuireHut',
      version: snapshot.version || null,
      source: null,
      scope: null,
      state: 'running',
      helpers: null,
      launches: projects === null ? null : projects > 0 ? [{ ref: 'email-projects', trigger: 'app' }] : [],
    },
  ]);
  const platform = snapshot.platform;
  return {
    ...record!,
    projects,
    system: platform === 'macos' ? 'macOS' : platform === 'windows' ? 'Windows' : platform === 'linux' ? 'Linux' : null,
  };
}

export function launchGuide(platform?: string) {
  const signIn =
    platform === 'macos'
      ? 'Login Items'
      : platform === 'windows'
        ? 'Startup apps'
        : platform === 'linux'
          ? 'your desktop’s autostart settings'
          : 'your account’s startup settings';
  return [
    {
      label: 'At sign-in',
      advice: 'Check ' + signIn + ' for an entry for this exact copy. A saved session can also reopen apps.',
    },
    {
      label: 'Before sign-in',
      advice:
        'Check the system service manager for a matching service and its start time. A service can start independently of your account.',
    },
    {
      label: 'After restoring a session',
      advice: 'Check whether your last session included this app and whether your desktop reopens windows after a restart.',
    },
    {
      label: 'When opening a file',
      advice: 'Check the default app for that file type. An Open With entry lists a choice, but another app may be the default.',
    },
    { label: 'When following a link', advice: 'Check the default app for that kind of link. Leave unfamiliar links unopened.' },
    {
      label: 'At a set time',
      advice:
        'Compare the last run in your task scheduler with when the app appeared. A matching schedule alone cannot confirm the cause.',
    },
    {
      label: 'While the window is hidden',
      advice:
        'QuireHut can keep working with its window hidden. Look for Show QuireHut in its menu beside the clock, where available.',
    },
  ];
}
