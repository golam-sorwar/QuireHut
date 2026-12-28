import { describe, expect, it } from 'vitest';
import { directAction, familyOf } from '@/lib/navigate';
import { searchTools } from '@/lib/search';
import { DEV_TOOLS } from '@/lib/devtools';
import { activeId, openReminder, openSearched, openTool, settings, tabs } from '@/lib/store';
import { toolById } from '@/lib/tools';

describe('workspace shortcuts', () => {
  it('opens a pinned Data Studio by its old id and finds it once under its old name', () => {
    settings.pins = ['data-studio'];
    openTool(settings.pins[0]!);
    expect(tabs.find((tab) => tab.id === activeId.value)).toMatchObject({
      kind: 'tool',
      tool: 'data-studio',
      title: 'Spreadsheet Studio',
    });
    expect(searchTools('data studio').map((t) => t.id)).toEqual(['data-studio']);
    expect(familyOf('data-studio', 'Automate')).toBe('Spreadsheets');
  });
  it('keeps new work in separate groups and conversion tools available', () => {
    for (const [id, title, group] of [
      ['document-studio', 'Document Studio', 'Documents'],
      ['notes', 'Notes & Reminders', 'Productivity'],
    ] as const) {
      expect(toolById(id)?.name).toBe(title);
      expect(familyOf(id, 'Automate')).toBe(group);
      expect(searchTools(title)[0]?.id).toBe(id);
    }
    for (const [name, id] of [
      ['Word to PDF', 'office-to-pdf'],
      ['Excel to PDF', 'sheets-to-pdf'],
    ] as const)
      expect(searchTools(name)[0]).toMatchObject({ id, view: 'form' });
  });
  it('adds API Studio after the eight developer shortcuts', () => {
    expect(DEV_TOOLS[8]).toMatchObject({ id: 'api', title: 'API Studio' });
    expect(directAction('api studio')).toEqual({ tool: 'developer-tools', values: { utility: 'api' } });
    expect(searchTools('API Studio')[0]?.id).toBe('developer-tools');
  });
});

it('opens New note from search with a fresh request in the same notebook', () => {
  expect(searchTools('new note')[0]?.id).toBe('notes');
  expect(directAction('new note')).toEqual({ tool: 'notes', values: { action: 'new' } });
  openTool('notes');
  const id = activeId.value;
  openTool('notes', [], { action: 'new', routeSerial: 2 });
  expect(activeId.value).toBe(id);
  expect(tabs.find((t) => t.id === id)).toMatchObject({ values: { action: 'new', routeSerial: 2 } });
});

it('opens a due note after search even when the reminder list was remounted', () => {
  openSearched('new note');
  const current = () => tabs.find((t) => t.id === activeId.value);
  const old = current();
  const serial = old?.kind === 'tool' ? old.values?.routeSerial : undefined;
  openReminder('classroom');
  const note = current();
  expect(note).toMatchObject({ id: old?.id, values: { action: 'read', noteId: 'classroom' } });
  expect(note?.kind === 'tool' && note.values?.routeSerial).not.toBe(serial);
});
