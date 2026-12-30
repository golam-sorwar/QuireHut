import { shallowRef } from 'vue';
import type { Command } from '@/bindings/Command';
import type { CareResult } from '@/bindings/CareResult';
import type { CareTidyResult } from '@/bindings/CareTidyResult';

// A window may outlive several Care tabs. Never keep file names, grants or
// uninstall commands here. Only the broker knows what can still be restored.
const events = {
  held: ['Moved to Recovery', 'Review available files below.'],
  restored: ['Restored from Recovery', 'Existing files stayed in place.'],
  trashed: ['Moved to Trash', 'Empty Trash to reclaim space.'],
  discarded: ['Deleted cache files', 'Permanent. There is no undo.'],
  sorted: ['Sorted Downloads', 'Review Downloads moves below.'],
  unsorted: ['Returned to Downloads', 'Existing files stayed in place.'],
  clear: ['Cleared the recent list', 'Check Privacy for undo.'],
  undo: ['Restored the recent list', 'Newer entries keep their place.'],
  release: ['Discarded the recent list backup', 'Permanent. There is no undo.'],
  monitor: ['Changed warnings', 'Review in Fix it.'],
  speed: ['Changed how QuireHut works', 'Review in Speed.'],
  speedUndo: ['Restored the previous speed', 'Review in Speed.'],
  uninstall: ['Requested app removal', 'Check Apps for the outcome. There is no undo here.'],
} as const;
type Kind = keyof typeof events;
interface Entry {
  kind: Kind;
  time: number;
  completed?: number;
  total?: number;
}
export const timeline = shallowRef<Entry[]>([]);
export function noteChange(kind: Kind, completed?: number, total?: number) {
  timeline.value = [{ kind, time: Date.now(), completed, total }, ...timeline.value.slice(0, 63)];
}
export function eventLabel(kind: Kind) {
  return events[kind];
}
export function recordChange(command: Command, result: unknown) {
  switch (command.do) {
    case 'careApply':
    case 'careRestore':
    case 'careTrashItems':
    case 'careDiscardCache': {
      const [kind, done] =
        command.do === 'careApply'
          ? (['held', 'moved'] as const)
          : command.do === 'careRestore'
            ? (['restored', 'restored'] as const)
            : command.do === 'careTrashItems'
              ? (['trashed', 'trashed'] as const)
              : (['discarded', 'discarded'] as const);
      const outcomes = (result as CareResult)?.outcomes;
      if (Array.isArray(outcomes)) noteChange(kind, outcomes.filter((item) => item.status === done).length, command.items.length);
      break;
    }
    case 'careTidyApply':
    case 'careTidyUndo': {
      const moving = command.do === 'careTidyApply';
      const items = (result as CareTidyResult)?.items;
      if (Array.isArray(items))
        noteChange(
          moving ? 'sorted' : 'unsorted',
          items.filter((i) => i.status === (moving ? 'moved' : 'restored')).length,
          command.items.length,
        );
      break;
    }
    case 'careHistory':
      if (command.action === 'clear' || command.action === 'undo' || command.action === 'release') noteChange(command.action);
      break;
    case 'careSetMonitor':
      noteChange('monitor');
      break;
    case 'careAppRemove':
      noteChange('uninstall');
      break;
  }
}
