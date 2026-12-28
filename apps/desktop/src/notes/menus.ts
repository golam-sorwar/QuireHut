import { native } from '@/lib/bridge';
import type { WorkAction } from '@/components/work/action';
import type { useDraft } from './notebook';
import type { Notes } from './list/notes';
import type { Writing } from './write/writing';

/** What the menus can do beyond the open note, given by the studio itself. */
export interface Studio {
  create: () => void;
  quick: () => void;
  history: () => void;
  folder: () => void;
  importNotes: (undo?: boolean) => void;
  undoImport: () => boolean;
  search: () => void;
  picture: () => void;
  place: () => void;
  template: (title: string, text: string) => void;
  daily: () => void;
  organize: () => void;
  remind: () => void;
  remove: () => void;
  startup: () => void;
}
type Menus = Record<string, WorkAction[]>;
const login = (s: Studio): WorkAction[] => (native ? [{ label: 'Start at login…', run: s.startup }] : []);

/** The menus above a note. */
export function noteMenus(
  { note, desk, dirty, change, save }: ReturnType<typeof useDraft>,
  { preview, source, switchSource, drawing, format, insert, checklist, addItem, insertTable }: Writing,
  { query, searches, saveSearch }: Notes,
  s: Studio,
  views: WorkAction[],
): Menus {
  const locked = !note.value || preview.value;
  return {
    File: [
      { label: 'New note', icon: 'plus', run: s.create },
      { label: 'Quick note', icon: 'note', run: s.quick },
      { label: 'Version history', icon: 'history', run: s.history, disabled: !note.value?.id },
      { label: 'Open Markdown folder…', icon: 'open', run: s.folder },
      { label: 'Import notes…', icon: 'import', run: () => s.importNotes() },
      ...(s.undoImport() ? [{ label: 'Undo import', run: () => s.importNotes(true) }] : []),
      { label: 'Save note', icon: 'save', run: () => save(), disabled: !dirty.value },
    ],
    Edit: [
      { label: 'Undo', icon: 'undo', run: () => desk.value?.undo(), disabled: !desk.value?.undoable.value },
      { label: 'Redo', icon: 'redo', run: () => desk.value?.redo(), disabled: !desk.value?.redoable.value },
      { label: 'Search notes', icon: 'search', run: s.search },
    ],
    View: [
      ...views,
      {
        label: 'Show source',
        icon: 'code',
        divide: true,
        checked: source.value,
        run: () => void switchSource(),
        disabled: !note.value,
      },
    ],
    Insert: [
      { label: 'Checklist', icon: 'checklist', run: checklist, disabled: locked },
      { label: 'Add an item', icon: 'plus', run: addItem, disabled: !note.value },
      { label: 'Table', icon: 'table', run: insertTable, disabled: locked },
      { label: 'Picture', icon: 'image', run: s.picture, disabled: locked },
      { label: 'Drawing', icon: 'pen', run: () => (drawing.value = true), disabled: locked },
      { label: 'Formula', icon: 'sigma', run: () => insert('$x = y$'), disabled: locked },
      {
        label: 'Link a place',
        icon: 'link',
        run: s.place,
        disabled: locked || (!!note.value && note.value.links.length >= 100),
      },
      { label: 'Link a note', icon: 'note', run: () => insert('[['), disabled: locked },
      { label: 'Meeting note', run: () => s.template('Meeting', '## Agenda\n\n## Decisions\n\n## Actions\n\n- [ ] ') },
      { label: 'Project plan', run: () => s.template('Project plan', '## Goal\n\n## Steps\n\n- [ ] ') },
      { label: 'Daily page', icon: 'calendar', run: s.daily },
    ],
    Format: [
      { label: 'Bullet list', icon: 'bullets', run: () => format({ do: 'bullets' }), disabled: locked },
      { label: 'Numbered list', icon: 'numbers', run: () => format({ do: 'numbers' }), disabled: locked },
      { label: 'Code', icon: 'code', run: () => format({ do: 'code' }), disabled: locked },
      { label: 'Heading', icon: 'heading', run: () => format({ do: 'heading', level: 2 }), disabled: locked },
      { label: 'Bold', icon: 'bold', run: () => format({ do: 'strong' }), disabled: locked },
      { label: 'Italic', icon: 'italic', run: () => format({ do: 'emphasis' }), disabled: locked },
      { label: 'Strike through', icon: 'strike', run: () => format({ do: 'strike' }), disabled: locked },
    ],
    Tools: [
      { label: 'Organize note', icon: 'folder', run: s.organize, disabled: !note.value },
      {
        label: 'Save search',
        icon: 'search',
        run: saveSearch,
        disabled: !query.value.trim() || searches.value.includes(query.value.trim()),
      },
      { label: 'Remind me', icon: 'bell', run: s.remind, disabled: !note.value },
      {
        label: note.value?.pinned ? 'Unpin note' : 'Pin note',
        disabled: !note.value,
        run: () => change({ pinned: !note.value?.pinned }),
      },
      ...login(s),
      { label: 'Move to Deleted', icon: 'trash', disabled: !note.value?.id, run: s.remove },
    ],
  };
}

/** What a board, a calendar or the day offers. */
export interface Plan {
  create: () => void;
  importCalendar: () => void;
  exportCalendar: () => void;
  undo: () => void;
  redo: () => void;
  refresh: () => void;
  restore: unknown;
  repeatMove: unknown;
}
/** The menus above Today, Board and Calendar. */
export function taskMenus(plan: Plan | null, s: Studio, views: WorkAction[]): Menus {
  return {
    File: [
      { label: 'New task', icon: 'plus', run: () => plan?.create() },
      { label: 'Import calendar…', icon: 'import', run: () => plan?.importCalendar() },
      { label: 'Export calendar…', icon: 'export', run: () => plan?.exportCalendar() },
    ],
    Edit: [
      { label: 'Undo task change', icon: 'undo', run: () => plan?.undo(), disabled: !plan?.restore },
      { label: 'Redo task change', icon: 'redo', run: () => plan?.redo(), disabled: !plan?.repeatMove },
    ],
    View: views,
    Tools: [{ label: 'Refresh tasks', icon: 'retry', run: () => plan?.refresh() }, ...login(s)],
  };
}
