import type { IconName } from '@/lib/icons';

export interface WorkAction {
  label: string;
  run: () => void;
  disabled?: boolean;
  icon?: IconName;
  /** The shortcut as people read it, such as ⌘Z. */
  keys?: string;
  /** Set for a choice that is either on or off. */
  checked?: boolean;
  /** Draws a line above this entry. */
  divide?: boolean;
}
export interface WorkMenu extends Omit<WorkAction, 'run' | 'keys' | 'checked'> {
  items: readonly MenuEntry[];
}
export type MenuEntry = WorkAction | WorkMenu;

/** Every action inside the entries, with the names of the menus that lead to it. */
export function flatten(entries: readonly MenuEntry[], path: string): (WorkAction & { path: string })[] {
  return entries.flatMap((e) => ('items' in e ? flatten(e.items, path + ' › ' + e.label) : [{ ...e, path }]));
}
