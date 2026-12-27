import type { CareActivity } from '@/bindings/CareActivity';
import type { CareProcess } from '@/bindings/CareProcess';
import type { AppsInventory } from '@/bindings/AppsInventory';

type Judgement = 'Comfortable' | 'Working' | 'Busy' | 'Short of memory' | 'Warm' | 'Checking' | 'Unknown';
type Verdict = { label: Judgement; detail: string; heavy?: string };
export type SpeedReading = CareActivity & { watchMs?: number; sustainedBusy?: boolean; heavyApp?: string };
export type AppGroup = CareProcess & { parts: CareProcess[] };

const normalized = (name: string) =>
  name
    .replace(/\.exe$/i, '')
    .trim()
    .toLowerCase();
const aliases: Record<string, string> = {
  chrome: 'Google Chrome',
  'google-chrome': 'Google Chrome',
  msedge: 'Microsoft Edge',
  firefox: 'Firefox',
  'firefox-bin': 'Firefox',
  chromium: 'Chromium',
  brave: 'Brave Browser',
  code: 'Visual Studio Code',
};

export function appArtwork(inventory?: AppsInventory) {
  const matches = new Map<string, string>();
  for (const source of inventory?.sources ?? []) {
    if (source.kind !== 'app') continue;
    for (const entry of source.entries) {
      if (!entry.name) continue;
      const key = normalized(entry.name);
      matches.set(key, matches.has(key) ? '' : entry.token);
    }
  }
  return (name: string) => {
    const key = normalized(name);
    const alias = Object.hasOwn(aliases, key) ? aliases[key] : undefined;
    return matches.get(key) ?? (alias ? matches.get(normalized(alias)) : undefined) ?? '';
  };
}

function helper(child: CareProcess, parent: CareProcess) {
  const name = normalized(child.name);
  const base = normalized(parent.name);
  // A similar name alone proves nothing. The broker supplies a parent only
  // if the same unambiguous relationship survived both observations.
  if (child.parent !== parent.name || name === base) return false;
  if (name.startsWith(base + ' helper') || name.startsWith(base + ' renderer') || name.startsWith(base + ' gpu')) return true;
  return (
    /(?:chrome|edge|chromium|firefox|safari|brave|vivaldi|opera|webkit)/.test(base) &&
    /^(?:isolated web co(?:ntent)?|web content|webextensions|gpu process|socket process|utility process|rdd process|privileged cont(?:ent)?|plugin-container|com\.apple\.webkit\.(?:webcontent|networking|gpu))$/.test(
      name,
    )
  );
}

function added(left: number | null, right: number | null, limit: number) {
  if (left === null || right === null) return null;
  const sum = left + right;
  return Number.isFinite(sum) && sum <= limit ? sum : null;
}

export function groupedActivity(activity: CareActivity): AppGroup[] {
  const rows = new Map(activity.entries.map((row) => [row.name, row]));
  const groups = new Map<string, AppGroup>();
  for (const row of activity.entries) {
    let owner = row;
    const visited = new Set([owner.name]);
    while (owner.parent && visited.size < 8) {
      const parent = rows.get(owner.parent);
      if (!parent || visited.has(parent.name) || !helper(owner, parent)) break;
      owner = parent;
      visited.add(owner.name);
    }
    const group: AppGroup = groups.get(owner.name) ?? { ...owner, instances: 0, cpuPercent: 0, memoryBytes: 0, parts: [] };
    group.instances += row.instances;
    group.cpuPercent = added(group.cpuPercent, row.cpuPercent, 100);
    group.memoryBytes = added(group.memoryBytes, row.memoryBytes, Number.MAX_SAFE_INTEGER);
    group.parts.push(row);
    groups.set(owner.name, group);
  }
  return [...groups.values()];
}

export function programCount(activity: CareActivity | null | undefined) {
  if (!activity) return undefined;
  const count = activity.processCount ?? activity.entries.reduce((n, row) => n + row.instances, 0);
  return count > 0 && Number.isSafeInteger(count) ? count : undefined;
}

export function share(value: number | null | undefined) {
  if (value == null || !Number.isFinite(value)) return 'Unavailable';
  if (value > 0 && value < 0.1) return '<0.1%';
  return value.toLocaleString(undefined, { maximumFractionDigits: 1 }) + '%';
}

export function coreShare(value: number | null | undefined, cores: number | undefined) {
  if (value == null || !cores || !Number.isFinite(cores)) return share(value);
  const used = (value * cores) / 100;
  const amount = used > 0 && used < 0.1 ? '<0.1' : used.toLocaleString(undefined, { maximumFractionDigits: 1 });
  return amount + ' of ' + cores + (cores === 1 ? ' core' : ' cores');
}

export function nativeShare(platform: string | undefined, value: number | null, cores: number | undefined) {
  if (platform === 'windows') return 'Task Manager · ' + share(value) + ' of total CPU';
  if (!cores || value === null) return 'Per-core reading unavailable';
  const unit = platform === 'macos' ? 'Activity Monitor' : 'top';
  return unit + ' · ' + share(value * cores) + ' CPU (100% per core)';
}

export function memoryMeasure(platform?: string) {
  if (platform === 'macos') return 'Activity Monitor · physical memory footprint';
  if (platform === 'windows') return 'Task Manager · private working set';
  if (platform === 'linux') return 'Linux PSS · shared pages count proportionally';
  return 'Memory measure unavailable';
}

export function speedVerdict(activity: CareActivity | null | undefined, exporting = false): Verdict {
  const sample: SpeedReading | null | undefined = activity;
  if (!sample) return { label: 'Unknown', detail: 'No current processor reading.' };
  if (sample.thermalPressure === 'High' || sample.thermalPressure === 'Critical')
    return { label: 'Warm', detail: 'The system reports heat. Let demanding work finish.' };
  if (sample.memoryPressure === true) {
    const largest = groupedActivity(sample)
      .filter((row) => row.memoryBytes != null && row.memoryBytes > 0)
      .sort((a, b) => b.memoryBytes! - a.memoryBytes!)[0];
    return {
      label: 'Short of memory',
      detail: largest ? largest.name + ' uses the most memory among the apps measured.' : 'The system reports memory pressure.',
    };
  }
  const whole = sample.totalCpuPercent;
  if (whole == null || !Number.isFinite(whole) || whole < 0 || whole > 100)
    return { label: 'Unknown', detail: 'Whole-computer CPU use is unavailable.' };
  if (sample.watchMs != null && sample.watchMs < 10_000) {
    return {
      label: 'Checking',
      detail: share(whole) + ' of the processor · ' + Math.floor(sample.watchMs / 1000) + ' of 10 seconds',
    };
  }
  const heavy = sample.heavyApp;
  const high = whole > 80 && sample.sustainedBusy === true;
  const label: Judgement = high ? 'Busy' : whole >= 50 ? 'Working' : 'Comfortable';
  if (exporting && (high || heavy)) {
    return { label: 'Working', detail: 'QuireHut has active work. Higher processor use can be expected.' };
  }
  if (heavy) {
    return {
      label,
      heavy,
      detail: heavy + ' is working hard. It used over a quarter of the processor for ten seconds.',
    };
  }
  if (whole >= 50 && (sample.systemCpuPercent ?? 0) > whole / 2) {
    return { label, detail: 'Most processor use is outside the measured apps. See system and other accounts.' };
  }
  return { label, detail: share(whole) + ' of the processor in use' + (high ? ' after ten seconds above 80%.' : '.') };
}
