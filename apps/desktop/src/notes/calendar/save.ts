import { call } from '@/lib/bridge';
import { custom } from '../board/repeats';
import type { Task } from '../board/tasks';
import { taskZones } from '../reminders/tasks';
import { writeCalendar } from './ics';

/**
 * Saves open tasks with a date as a calendar file on this computer. Gives the words to show, or nothing when the person
 * chose no place. A task keeps its id, so a calendar that reads a later file updates the entry and adds no second one.
 */
export async function saveCalendar(tasks: Task[], name: string, unchanged: () => Promise<boolean>) {
  const dated = tasks.filter((t) => t.date && t.column !== 'Done');
  if (!dated.length) throw new Error('Add a date to an open task before exporting.');
  if (dated.some(custom)) throw new Error('Calendar files cannot keep custom repeats. Filter out those tasks before exporting.');
  const choice = await call('pickSave', { name });
  if (!choice) return;
  if (!(await unchanged())) throw new Error('The task list changed or could not be checked. Review it before exporting.');
  const text = writeCalendar(dated, taskZones());
  await call('runTool', {
    kind: 'calendar.write',
    handles: [],
    params: { text },
    saveGrant: choice.grant,
  });
  const count = text.match(/^BEGIN:VEVENT\r$/gm)?.length ?? 0;
  return 'Saved a calendar with ' + count + (count === 1 ? ' task.' : ' tasks.');
}
