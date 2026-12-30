import type { NoteFile } from '@/bindings/NoteFile';
import { spans } from '../code';
import { applyChanges, readTasks, reference, type Task } from './tasks';

/** Relationships are local to one note. A copied or malformed marker cannot identify either end. */
export function waiting(tasks: Task[]) {
  const lookup = new Map<string, Task | null>();
  for (const task of tasks) {
    if (!task.line.includes('@id:')) continue;
    const markers = [...task.line.matchAll(/(?:^|\s)@id:(\S*)/g)];
    const unique =
      markers.length === 1 && task.taskId && !spans(task.line).some(([a, z]) => a <= markers[0]!.index && markers[0]!.index < z);
    for (const marker of markers) {
      const key = task.note + ':' + marker[1];
      lookup.set(key, unique && !lookup.has(key) ? task : null);
    }
  }
  const find = (task: Task, id: string) => lookup.get(task.note + ':' + id);
  // Walk each chain once, even if a note has a very long cycle or many tasks waiting on the same one.
  const checked = new Map<Task, string>();
  function problem(first: Task) {
    const path = new Set<Task>();
    let task = first;
    let issue = '';
    while (!checked.has(task)) {
      if (path.has(task)) {
        issue = 'These tasks form a cycle.';
        break;
      }
      path.add(task);
      if (!task.taskId || find(task, task.taskId) !== task) {
        issue = 'A task id is missing or repeated.';
        break;
      }
      if (task.repeat !== 'once') {
        issue = 'A task repeats.';
        break;
      }
      if (task.after === undefined) break;
      const next = find(task, task.after);
      if (!next) {
        issue = !task.after
          ? 'The link is incomplete or repeated.'
          : next === null
            ? 'A task id is repeated.'
            : 'The other task is missing.';
        break;
      }
      task = next;
    }
    issue ||= checked.get(task) ?? '';
    for (const row of path) checked.set(row, issue);
    return issue;
  }
  const labels = new Map<string, string>();
  for (const task of tasks) {
    if (task.after === undefined) continue;
    const issue = problem(task);
    const target = find(task, task.after);
    if (issue || !target) labels.set(task.key, 'Unresolved: ' + issue);
    else labels.set(task.key, target.column === 'Done' ? `Ready: ${target.title} is done` : `Waiting on: ${target.title}`);
  }
  return { labels, problem };
}

/** Both markers and the link must be saved and undone together. Offset is only a selection within this revision. */
export function changeWait(note: NoteFile, source: Task, target: Task | null) {
  const rows = readTasks(note);
  function current(selected: Task) {
    const row = rows.find((t) => t.offset === selected.offset);
    if (selected.note !== note.id || selected.revision !== note.revision || !row || row.line !== selected.line)
      throw new Error('This note changed. Reopen the task to choose again.');
    return row;
  }
  const from = current(source);
  const line = reference(from.line).text;
  if (!target) {
    if (from.after === undefined) throw new Error('There is no link to remove.');
    if (!readTasks({ ...note, text: line }).length) throw new Error('Give this task a title in the note first.');
    return { ...note, text: note.text.slice(0, from.offset) + line + note.text.slice(from.end) };
  }
  const to = current(target);
  if (from === to) throw new Error('A task cannot wait on itself.');
  if ([from, to].some((t) => t.column === 'Done' || t.repeat !== 'once'))
    throw new Error('Choose two open tasks that do not repeat.');
  if (from.after === '') throw new Error('Remove the unclear waiting link first.');
  const id = to.taskId ?? crypto.randomUUID();
  const replacement = line + (from.taskId ? '' : ' @id:' + crypto.randomUUID()) + ' @after:' + id;
  const edits = [{ task: from, replacement }];
  if (!to.taskId) edits.push({ task: to, replacement: to.line + ' @id:' + id });
  const changed = applyChanges(note, edits);
  const next = readTasks(changed);
  const linked = next[rows.indexOf(from)];
  if (!linked || linked.after !== id) throw new Error('Check the task lines in the note.');
  const issue = waiting(next).problem(linked);
  if (issue) throw new Error(issue);
  return changed;
}
