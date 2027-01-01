import { native } from '@/lib/bridge';
import type { WorkAction } from '@/components/work/action';
import { combo, label } from '@/lib/shortcuts';
import type { useDraft } from './notebook';
import type { Notes } from './list/notes';
import { templates } from './templates';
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
  navigate: (mode: 'find' | 'outline') => void;
  picture: () => void;
  /** Whether the cursor of the note is at a picture, and its tools. */
  atPicture: () => boolean;
  pictureTools: () => void;
  file: () => void;
  place: () => void;
  template: (title: string, text: string, tags?: string[]) => void;
  /** Begins a new note like one that serves as a template. */
  like: (id: string) => void;
  templates: () => { id: string; title: string }[];
  share: (pages: boolean) => void;
  backup: () => void;
  restore: (undo?: boolean) => void;
  undoRestore: () => boolean;
  calendar: () => void;
  daily: () => void;
  meeting: () => void;
  dailyTemplate: () => void;
  organize: () => void;
  remind: () => void;
  remove: () => void;
  startup: () => void;
}
type Menus = Record<string, WorkAction[]>;
const login = (s: Studio): WorkAction[] => (native ? [{ label: 'Start at login…', run: s.startup }] : []);

/** The menus above a note. */
export function noteMenus(
  { note, desk, dirty, change, save, setTags }: ReturnType<typeof useDraft>,
  { preview, source, switchSource, drawing, format, look, insert, checklist, tick, addItem, insertTable }: Writing,
  { query, searches, saveSearch, rule }: Notes,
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
      { label: 'Print or save as PDF…', icon: 'print', divide: true, run: () => s.share(true), disabled: !note.value },
      { label: 'Save as Word, web page or other…', icon: 'export', run: () => s.share(false), disabled: !note.value },
      { label: 'Save tasks as calendar…', icon: 'calendar', run: s.calendar, disabled: !note.value?.id },
      { label: 'Back up notebook…', icon: 'export', divide: true, run: s.backup },
      { label: 'Restore a backup…', icon: 'import', run: () => s.restore() },
      ...(s.undoRestore() ? [{ label: 'Undo restore', run: () => s.restore(true) }] : []),
      { label: 'Save note', icon: 'save', run: () => save(), disabled: !dirty.value },
    ],
    Edit: [
      { label: 'Undo', icon: 'undo', run: () => desk.value?.undo(), disabled: !desk.value?.undoable.value },
      { label: 'Redo', icon: 'redo', run: () => desk.value?.redo(), disabled: !desk.value?.redoable.value },
      { label: 'Search notes', icon: 'search', run: s.search },
      {
        label: 'Find and replace in note',
        icon: 'search',
        keys: label(combo('md-replace')),
        run: () => s.navigate('find'),
        disabled: locked,
      },
    ],
    View: [
      ...views,
      {
        label: 'Note outline',
        icon: 'heading',
        keys: label(combo('md-side')),
        run: () => s.navigate('outline'),
        disabled: locked,
      },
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
      {
        label: 'Tick a task or open it again',
        icon: 'check',
        keys: label('Mod+Enter'),
        run: () => void tick(),
        disabled: locked,
      },
      { label: 'Add an item', icon: 'plus', run: addItem, disabled: !note.value },
      { label: 'Table', icon: 'table', run: insertTable, disabled: locked },
      { label: 'Picture', icon: 'image', run: s.picture, disabled: locked },
      { label: 'File…', icon: 'doc', run: s.file, disabled: locked },
      { label: 'Drawing', icon: 'pen', run: () => (drawing.value = true), disabled: locked },
      { label: 'Formula', icon: 'sigma', run: () => insert('$x = y$'), disabled: locked },
      {
        label: 'Link a place',
        icon: 'link',
        run: s.place,
        disabled: locked || (!!note.value && note.value.links.length >= 100),
      },
      { label: 'Link a note', icon: 'note', run: () => insert('[['), disabled: locked },
      ...templates.map((t, i) => ({ label: t.name, divide: !i, run: () => s.template(t.title, t.text) })),
      { label: 'New meeting with open actions', run: s.meeting, disabled: !note.value },
      { label: 'Daily page', icon: 'calendar', run: s.daily },
      ...s.templates().map((t) => ({ label: 'New from “' + t.title + '”', run: () => s.like(t.id) })),
    ],
    Format: [
      { label: 'Bullet list', icon: 'bullets', run: () => format({ do: 'bullets' }), disabled: locked },
      { label: 'Numbered list', icon: 'numbers', run: () => format({ do: 'numbers' }), disabled: locked },
      { label: 'Code', icon: 'code', run: () => format({ do: 'code' }), disabled: locked },
      { label: 'Heading', icon: 'heading', run: () => format({ do: 'heading', level: 2 }), disabled: locked },
      { label: 'Bold', icon: 'bold', run: () => format({ do: 'strong' }), disabled: locked },
      { label: 'Italic', icon: 'italic', run: () => format({ do: 'emphasis' }), disabled: locked },
      { label: 'Strike through', icon: 'strike', run: () => format({ do: 'strike' }), disabled: locked },
      { label: 'Underline', icon: 'underline', run: () => look('under'), disabled: locked },
      { label: 'Highlight', icon: 'highlight', run: () => look('mark'), disabled: locked },
      {
        label: 'Picture tools',
        icon: 'image',
        keys: label('Shift+F10'),
        divide: true,
        run: s.pictureTools,
        disabled: locked || !s.atPicture(),
      },
    ],
    Tools: [
      { label: 'Organize note', icon: 'folder', run: s.organize, disabled: !note.value },
      {
        label: 'Save search',
        icon: 'search',
        run: saveSearch,
        disabled: !query.value.trim() || !!rule.value.error || searches.value.includes(query.value.trim()),
      },
      { label: 'Remind me', icon: 'bell', run: s.remind, disabled: !note.value },
      {
        label: note.value?.pinned ? 'Unpin note' : 'Pin note',
        disabled: !note.value,
        run: () => change({ pinned: !note.value?.pinned }),
      },
      {
        label: 'Use as a template',
        checked: !!note.value?.tags.includes('template'),
        disabled: !note.value,
        run: () => {
          const tags = note.value?.tags ?? [];
          setTags((tags.includes('template') ? tags.filter((t) => t !== 'template') : [...tags, 'template']).join(', '));
        },
      },
      {
        label: 'Use as daily template',
        checked: !!note.value?.tags.includes('daily-template'),
        disabled: !note.value,
        run: s.dailyTemplate,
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
  /** A change of several notes that one Undo takes back together. */
  grouped?: unknown;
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
      { label: 'Undo task change', icon: 'undo', run: () => plan?.undo(), disabled: !(plan?.restore || plan?.grouped) },
      { label: 'Redo task change', icon: 'redo', run: () => plan?.redo(), disabled: !plan?.repeatMove },
    ],
    View: views,
    Tools: [{ label: 'Refresh tasks', icon: 'retry', run: () => plan?.refresh() }, ...login(s)],
  };
}
