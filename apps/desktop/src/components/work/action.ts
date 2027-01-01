import type { IconName } from '@/lib/icons';

export interface WorkAction {
  label: string;
  run: () => void;
  /** Already supplied by the tool catalogue in search and the command palette. */
  catalogue?: boolean;
  disabled?: boolean;
  icon?: IconName;
  /** The shortcut as people read it, such as ⌘Z. */
  keys?: string;
  /** Set for a choice that is either on or off. */
  checked?: boolean;
  /** Draws a line above this entry. */
  divide?: boolean;
  /** How the entry's words look, for a choice that is a look itself. */
  look?: string;
}
export interface WorkMenu extends Omit<WorkAction, 'run' | 'keys' | 'checked' | 'look'> {
  items: readonly MenuEntry[];
}
export type MenuEntry = WorkAction | WorkMenu;

/** Every action inside the entries, with the names of the menus that lead to it. */
export function flatten(entries: readonly MenuEntry[], path: string): (WorkAction & { path: string })[] {
  return entries.flatMap((e) => {
    if (!('items' in e)) return [{ ...e, path }];
    return e.disabled ? [] : flatten(e.items, path + ' › ' + e.label);
  });
}
