import type { MenuEntry, WorkAction } from '@/components/work/action';
import { call } from '@/lib/bridge';
import type { IconName } from '@/lib/icons';
import { pdfSearch, searchLabel } from '@/lib/search';
import { active, openFiles, openSearched, openTool, report } from '@/lib/store';
import { pdfActions, pdfMenus, pdfShortcuts, toolById } from '@/lib/tools';

export async function choosePdf() {
  try {
    const files = await call('pickFiles', { many: true, kinds: ['pdf'] });
    if (files.length > 1 && active.value.kind === 'document') openTool('pdf-studio', [], { start: true });
    if (files.length) await openFiles(files);
  } catch (error) {
    report(error);
  }
}

const descriptions = {
  'compress-pdf': 'Reduce file size',
  merge: 'Combine files',
  split: 'Save selected pages',
  'convert-pdf': 'To or from PDF',
};

export function shortcuts() {
  return pdfShortcuts.flatMap((id) => {
    const tool = toolById(id);
    return tool ? [{ id, icon: tool.icon, label: tool.pdf?.[2] ?? 'Convert', description: descriptions[id] }] : [];
  });
}

export function findTools(query: string) {
  return pdfSearch(query).map((tool) => ({
    label: searchLabel(query, tool),
    icon: tool.icon,
    path: tool.pdf ? [tool.pdf[0], ...tool.pdf.slice(2, -1)].join(' › ') : 'PDF Studio',
    run: () => openSearched(query, tool.id),
  }));
}

interface Controls {
  save: WorkAction;
  print: WorkAction;
  undo: WorkAction;
  redo: WorkAction;
  find: WorkAction;
  view: MenuEntry;
  home: WorkAction;
}

/** A destination such as Split owns its choices. Only groups without a destination open another menu. */
export function menus(run: (id: string) => void, controls: Controls): Record<string, MenuEntry[]> {
  const entries = (menu: (typeof pdfMenus)[number]) => {
    const rows = pdfActions.filter((a) => a.menu === menu && toolById(a.id));
    const groups = new Map<string, MenuEntry>();
    function item(id: string, label: string): WorkAction {
      return { label, icon: toolById(id)!.icon, catalogue: true, run: () => run(id) };
    }
    for (const { id, path } of rows) {
      const [label, child] = path;
      if (!label || groups.has(label)) continue;
      if (label === 'Print') groups.set(label, controls.print);
      else if (label === 'Create PDF' || label === 'Convert') {
        const target = label === 'Convert' ? 'convert-pdf' : 'create-pdf';
        if (toolById(target)) groups.set(label, item(target, label));
      } else {
        const destination = rows.find((a) => a.path[0] === label && a.path.length === 1);
        if (destination || !child || id === 'split') groups.set(label, item(destination?.id ?? id, label));
        else {
          const icons: Record<string, IconName> = { Password: 'lock', Watermark: 'stamp', 'Page numbering': 'hash' };
          groups.set(label, {
            label,
            icon: icons[label] ?? toolById(id)!.icon,
            items: rows.filter((a) => a.path[0] === label).map((a) => item(a.id, a.path[1]!)),
          });
        }
      }
    }
    const items = [...groups.values()];
    if (menu === 'File') {
      const create = groups.get('Create PDF');
      groups.delete('Print');
      groups.delete('Create PDF');
      return [
        { label: 'Open PDF', icon: 'open', run: choosePdf },
        ...(create ? [create] : []),
        controls.save,
        controls.print,
        ...groups.values(),
        controls.view,
        controls.home,
      ] satisfies MenuEntry[];
    }
    if (menu === 'Edit') items.unshift(controls.undo, controls.redo);
    if (menu === 'Scan & read') items.splice(1, 0, controls.find);
    if (menu === 'Pages') {
      const order = ['Merge', 'Split', 'Organise pages', 'Page numbering'];
      items.sort((a, b) => order.indexOf(a.label) - order.indexOf(b.label));
    }
    return items;
  };
  return Object.fromEntries(pdfMenus.map((menu) => [menu, entries(menu)]));
}
