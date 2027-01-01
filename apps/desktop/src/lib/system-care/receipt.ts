import type { CareItem } from '@/bindings/CareItem';
import type { PlanKind } from './check';
import { appsToClose, listed, toolToClose } from './cleanup/impact';
import { hasBuilds } from './cleanup/idle';
import { bytes, plural } from '@/lib/format';

export type Action = 'move' | 'restore' | 'discard' | 'trash';
/** What kept an item from changing. The last ones come from the broker, the first ones from the page. */
export interface Left {
  action: Action;
  why: 'stopped' | 'access' | 'old' | 'kept' | 'unverified' | 'skipped' | 'in-use' | 'ask' | 'conflict' | 'untrashed';
}
export interface Measured {
  action: Action;
  before?: number;
  after?: number;
}

function reason({ action, why }: Left, kind: PlanKind, items: readonly CareItem[], bin: string) {
  const again = action === 'move' ? 'check again' : 'try again';
  switch (why) {
    case 'stopped':
      return action === 'move' ? 'You stopped. Check again to continue.' : 'You stopped. Nothing else left Recovery.';
    case 'access':
      return 'Access was withdrawn during the move. Check again with the access you allow.';
    case 'old':
      return 'This review was more than five minutes old. Review the files again.';
    case 'kept':
      return 'This source is on your Ignore list. Take it off the list to move its files.';
    case 'in-use': {
      const builds = hasBuilds(items) ? ['Cargo, npm and other build tools'] : [];
      const tools = new Set([...items.map((item) => toolToClose(item.source)).filter(Boolean), ...builds]);
      const apps = appsToClose(items.map((item) => ({ kind, item })));
      const all = [...tools, ...apps];
      return `A program may be using these files. ${all.length ? `Close ${listed(all)}, then ${again}.` : `Close it, then ${again}.`}`;
    }
    case 'ask':
      return `An open program may be installing or building something. Wait until it has finished, then ${again}.`;
    case 'conflict':
      return 'Another file has that name now. Rename that file, then undo again.';
    case 'untrashed':
      return `${bin} did not take everything. Check that it is on for this drive, then try again, or undo the move.`;
    case 'skipped': {
      if (action !== 'move') return 'QuireHut could not confirm that nothing changed. Open Recovery to look.';
      const apps = appsToClose(items.map((item) => ({ kind, item })));
      return `Changed after the check, or used by an app. ${apps.length ? `Close ${listed(apps)}, then check` : 'Check'} again.`;
    }
    case 'unverified':
      return 'QuireHut could not confirm what happened. Open Recovery to see what is there before you try again.';
  }
}

/** One line for each reason, with what to do next. */
export function leftGroups(part: { kind: PlanKind; items: CareItem[]; left: ReadonlyMap<string, Left> }, bin: string) {
  const groups = new Map<string, { left: Left; items: CareItem[] }>();
  for (const item of part.items) {
    const left = part.left.get(item.id);
    if (!left) continue;
    const key = left.action + left.why;
    const group = groups.get(key) ?? { left, items: [] };
    group.items.push(item);
    groups.set(key, group);
  }
  return [...groups].map(([key, { left, items }]) => {
    const where = left.why === 'unverified' ? 'not verified' : left.action === 'move' ? 'left in place' : 'not changed';
    const size = bytes(items.reduce((sum, item) => sum + item.bytes, 0));
    return { key, title: `${plural(items.length, 'item')} ${where} · ${size}`, words: reason(left, part.kind, items, bin) };
  });
}

/** The measured free space, and why it can differ from the size of the files. */
export function spaceWords({ action, before, after }: Measured, bin: string) {
  const change = before == null || after == null ? null : after - before;
  const why = {
    move: 'Moving frees nothing yet, because Recovery is on the same drive.',
    trash: `The files use space until you empty ${bin}. QuireHut never empties it.`,
    discard: 'The system can take a while to give space back.',
    restore: 'Putting files back frees nothing.',
  }[action];
  return {
    summary:
      change === null
        ? 'Free-space change could not be measured.'
        : change > 0
          ? `${bytes(change)} more free space measured.`
          : 'No increase in free space measured.',
    reading:
      change === null
        ? 'Could not be measured this time'
        : `${bytes(before!)} before · ${bytes(after!)} after · ${change ? `${bytes(Math.abs(change))} ${change > 0 ? 'more' : 'less'}` : 'no change'}`,
    why: `${why} Other programs and the system change this number too.`,
  };
}
