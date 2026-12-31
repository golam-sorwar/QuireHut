import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { it, expect, vi, beforeEach, afterEach } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import NotesView from '@/views/NotesView.vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { dropped } from '@/lib/store';
import { shift, today } from '@/notes/board/tasks';
import { alerts } from '@/notes/reminders/schedule';
import { note, reminder } from './workspace-examples';
const call = vi.hoisted(() => vi.fn());
import { AppError } from '@/lib/bridge';
vi.mock('@/lib/bridge', async (original) => ({ ...(await original<typeof import('@/lib/bridge')>()), call }));
let notes: NoteFile[];
let wrapper: VueWrapper;
async function setup() {
  wrapper = mount(NotesView, { attachTo: document.body, props: { id: 'workspace' } });
  await flushPromises();
}
async function press(name: string) {
  const button = wrapper.findAll('button').find((b) => b.attributes('aria-label') === name || b.text() === name);
  expect(button, name).toBeDefined();
  await button!.trigger('click');
  await flushPromises();
}
beforeEach(() => {
  // These tests write into the source. What the finished look does is in notes-finished.test.ts.
  localStorage.setItem('quirehut-studio-layout', JSON.stringify({ 'notes.source': true }));
  notes = [
    { ...note, id: 'a', title: 'Reading', text: '- [ ] Read the chapter', tags: ['folder/Work', 'school'] },
    { ...note, id: 'b', title: today(), text: '- [ ] Prepare tea', tags: ['home'] },
  ];
  let serial = 0;
  call.mockImplementation(async (name, args) => {
    const ask = args?.ask;
    if (name === 'markdown') {
      const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
      if (ask.act === 'new') return { session: String(++serial), text: ask.text, frame };
      if (ask.act === 'wish' && ask.wish.ask === 'steps')
        return { answer: { type: 'patch', data: [{ ...frame, from: 0, gone: 0, by: 0, pieces: [], redraw: [] }] } };
      if (ask.act === 'wish') return { answer: { type: 'frame', data: frame } };
    }
    if (name === 'pickFiles') return [{ name: 'Campus.pdf', handle: 'opaque-file' }];
    if (name === 'linkFile') return 'c'.repeat(32);
    if (name === 'notebook') {
      if (ask.act === 'list' || ask.act === 'search') return { notes, deleted: [] };
      if (ask.act === 'read') return notes.find((n) => n.id === ask.id);
      if (ask.act === 'save') {
        const updated = { ...ask.note, revision: 'changed', id: ask.note.id || 'created' };
        notes = [updated, ...notes.filter((n) => n.id !== updated.id)];
        return updated;
      }
    }
  });
});
afterEach(() => {
  wrapper?.unmount();
  vi.clearAllMocks();
});
it('fills a custom daily page once without changing the template or its code examples', async () => {
  notes = [
    { ...notes[0]!, tags: ['Work'], text: '{{date}} · {{title}}\r\n- [x] Open\r\n```\r\n- [x] {{date}}\r\n```\r\n`{{date}}`' },
  ];
  await setup();
  await press('Tools');
  await press('Use as daily template');
  const original = notes[0]!;
  expect(original.tags).toEqual(['Work', 'daily-template']);
  expect(wrapper.get('.template-hint').text()).toContain('{{time}}');
  await press('Insert');
  await press('Daily page');
  expect(notes[0]).toMatchObject({
    title: today(),
    tags: ['Work'],
    text: `${today()} · ${today()}\r\n- [ ] Open\r\n\`\`\`\r\n- [x] {{date}}\r\n\`\`\`\r\n\`{{date}}\``,
  });
  expect(notes[1]).toEqual(original);
  await press('Insert');
  await press('Daily page');
  expect(notes).toHaveLength(2);
});
it('carries only unfinished actions into a new meeting without editing the earlier note', async () => {
  const original = (notes[0]!.text =
    '## Agenda\n- [ ] Not an action\n## Actions\n- [ ] Write\n- [x] Done\n~~~\n- [ ] Code\n~~~\n## Next\n- [ ] Later');
  await setup();
  await press('Insert');
  await press('New meeting with open actions');
  expect(notes[0]!.text).toContain('## Actions\n\n- [ ] Write');
  expect(notes[0]!.text).not.toMatch(/Not an action|Done|Code|Later/);
  expect(notes[1]!.text).toBe(original);
  // Asked a second time, the note from before is there already.
  const many = notes.length;
  await press('Insert');
  await press('New meeting with open actions');
  expect(notes).toHaveLength(many);
});
it('inserts a table, adds a checklist row, then links a file without dropping the draft', async () => {
  await setup();
  await press('Insert table');
  await press('Add an item');
  await press('Link a place');
  await press('Choose a file');
  await press('Add link');
  await vi.waitFor(() => expect(notes[0]!.links.some((s) => s.includes('Campus.pdf'))).toBe(true));
  expect(notes[0]!.text).toContain('| ---');
  expect(notes[0]!.text).toContain('Read the chapter');
  expect(notes[0]!.text.match(/- \[ \]/g)).toHaveLength(2);
  expect(wrapper.get('[aria-label="Linked places"]').text()).toContain('Campus.pdf');
});
it('loads the last live note and explicitly saved searches without keeping search history', async () => {
  const original = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    const ask = args?.ask;
    if (name === 'notebook' && ask.act === 'preferences') return { book: 'chosen', searches: ['deadline'], lastNote: 'b' };
    return original(name, args);
  });
  await setup();
  expect(wrapper.get<HTMLInputElement>('[aria-label="Title"]').element.value).toBe(today());
  await press('Search for deadline');
  const search = wrapper.get<HTMLInputElement>('[aria-label="Search notes"]');
  await search.setValue('temporary');
  expect(JSON.stringify(call.mock.calls.filter((c) => c[1]?.ask?.act === 'remember'))).not.toContain('temporary');
  await press('Save search');
  expect(call).toHaveBeenCalledWith('notebook', {
    ask: { act: 'remember', book: 'chosen', searches: ['deadline', 'temporary'] },
  });
  await press('Remove saved search for deadline');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'remember', book: 'chosen', searches: ['temporary'] } });
});

it('reopens the daily page instead of creating duplicates and supports explicit saved searches', async () => {
  await setup();
  await press('Insert');
  await press('Daily page');
  expect(wrapper.get<HTMLInputElement>('[aria-label="Title"]').element.value).toBe(today());
  const query = wrapper.get<HTMLInputElement>('[aria-label="Search notes"]');
  await query.setValue('chapter');
  await press('Save search');
  await query.setValue('tea');
  await press('Search for chapter');
  expect(query.element.value).toBe('chapter');
  await press('Remove saved search for chapter');
  expect(wrapper.find('[aria-label="Search for chapter"]').exists()).toBe(false);
});
it('combines note filters locally and sends only the remaining phrase to full-text search', async () => {
  notes[0] = { ...notes[0]!, tags: ['folder/Work/Meetings', 'New term/Day'], pinned: true };
  const original = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    const answer = await original(name, args);
    if (name === 'notebook' && ['list', 'search'].includes(args.ask.act)) answer.facts = { a: { open: 1 } };
    return answer;
  });
  await setup();
  const search = wrapper.get<HTMLInputElement>('[aria-label="Search notes"]');
  const rows = () => wrapper.findAll('.entry').map((b) => b.attributes('aria-label'));
  await search.setValue('tag:"New term" folder:Work is:pinned has:task title:read after:2026-01-01 before:2027-01-01');
  expect(rows()).toEqual(['Reading']);
  expect(call.mock.calls.some(([, a]) => a?.ask?.act === 'search')).toBe(false);
  await search.setValue('tag:"New term" Read the chapter');
  await vi.waitFor(() => expect(rows()).toEqual(['Reading']));
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'search', query: 'Read the chapter' } });
  expect(wrapper.get('.entry mark').text()).toBe('Read the chapter');
  await search.setValue('before:2026-02-30');
  expect(rows()).toHaveLength(0);
  expect(wrapper.get('.entries').text()).toContain('YYYY-MM-DD');
});

it('saves a named smart folder explicitly and reevaluates it when a note changes', async () => {
  const original = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    if (name === 'notebook' && args.ask.act === 'preferences') return { book: 'chosen', searches: ['deadline'] };
    return original(name, args);
  });
  await setup();
  await press('New smart folder');
  await wrapper.get('[aria-label="Smart folder name"]').setValue('Lessons');
  await wrapper.get('[aria-label="Search rule"]').setValue('tag:school');
  await press('Save smart folder');
  expect(call).toHaveBeenCalledWith('notebook', {
    ask: { act: 'remember', book: 'chosen', searches: ['deadline', 'collection:"Lessons" tag:school'] },
  });
  await press('Lessons');
  expect(wrapper.findAll('.entry').map((b) => b.attributes('aria-label'))).toEqual(['Reading']);
  await wrapper.get('[aria-label="Tags"]').setValue('home');
  await flushPromises();
  expect(wrapper.findAll('.entry')).toHaveLength(0);
  await press('Remove smart folder Lessons');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'remember', book: 'chosen', searches: ['deadline'] } });
});
it('filters board tasks by the tags and groups of the originating notes', async () => {
  await setup();
  await press('Board');
  expect(wrapper.find('[aria-label="Prepare tea"]').exists()).toBe(true);
  await wrapper.get('[aria-label="Task folder"]').setValue('Work');
  expect(wrapper.find('[aria-label="Prepare tea"]').exists()).toBe(false);
  expect(wrapper.find('[aria-label="Read the chapter"]').exists()).toBe(true);
  await wrapper.get('[aria-label="Task folder"]').setValue('');
  await wrapper.get('[aria-label="Task tag"]').setValue('home');
  expect(wrapper.find('[aria-label="Read the chapter"]').exists()).toBe(false);
  expect(wrapper.find('[aria-label="Prepare tea"]').exists()).toBe(true);
});
it('filters individual task lines without tagging their siblings or changing the note', async () => {
  const text = [
    `- [ ] Read #étude/1 #school ${today()} !high`,
    '  - [ ] Copy `example #school here`',
    `- [ ] Visit https://example.test/#school ${today()}`,
    '- [ ] Other #schoolwork',
    '```\n- [ ] Example #sample\n```',
  ].join('\n');
  notes[0]!.text = text;
  await setup();
  await press('Board');
  const tag = wrapper.get('[aria-label="Task tag"]');
  expect(tag.findAll('option').map((o) => o.text())).toEqual(expect.arrayContaining(['school', '#school', '#étude/1']));
  expect(tag.text()).not.toContain('#sample');
  await tag.setValue('#school');
  expect(wrapper.findAll('[data-task]').map((b) => b.text())).toEqual(['Read #étude/1 #school']);
  await wrapper.get('[aria-label="Task priority"]').setValue('low');
  expect(wrapper.findAll('[data-task]')).toHaveLength(0);
  await wrapper.get('[aria-label="Task priority"]').setValue('');
  await press('Today');
  expect(wrapper.findAll('[data-task-row]')).toHaveLength(1);
  await press('Calendar');
  const calendar = wrapper.get('section[aria-label="Calendar"]');
  expect(calendar.text()).toContain('Read #étude/1 #school');
  expect(calendar.text()).not.toContain('Visit https');
  await press('Weekly review');
  const review = document.querySelector('[role="dialog"]')!;
  expect(review.textContent).toContain('Your filters apply to tasks only');
  expect(review.querySelectorAll('[title="Edit task"]')).toHaveLength(1);
  review.querySelector<HTMLButtonElement>('[title="Edit task"]')!.click();
  await flushPromises();
  expect(document.querySelector<HTMLInputElement>('[role="dialog"] input[type="text"]')?.value).toBe('Read #étude/1 #school');
  expect(notes[0]).toMatchObject({ text, tags: ['folder/Work', 'school'] });
});
it('reviews overdue, undated and next seven days of tasks alongside recent notes and live reminders without saving', async () => {
  const now = Date.now();
  const day = today();
  notes[0]!.modified = now - 8 * 86400000;
  notes[0]!.text = [
    `- [ ] Late ${shift(day, -1)}`,
    `- [ ] First day ${day}`,
    `- [ ] Seventh day ${shift(day, 6)}`,
    `- [ ] Eighth day ${shift(day, 7)}`,
    `- [x] Already done ${day}`,
    '- [ ] Needs a date',
  ].join('\n');
  notes[1] = { ...notes[1]!, title: 'Recent ideas', modified: now, text: 'No checklist' };
  alerts.value = [
    { ...reminder, title: 'Still due', note: 'a', state: 'due', shown: [shift(day, -2)] },
    { ...reminder, id: 'r2', title: 'Call back', laterUntil: now + 60000 },
    { ...reminder, id: 'r3', title: 'Next repeat', repeat: 'daily', date: shift(day, -30) },
    { ...reminder, id: 'r4', title: 'Finished', state: 'done' },
    { ...reminder, id: 'r5', title: 'Not this week', laterUntil: now + 9 * 86400000 },
  ];
  try {
    await setup();
    await press('Today');
    call.mockClear();
    await press('Weekly review');
    const review = document.querySelector('[role="dialog"]')!;
    expect(review.querySelector('[aria-label="Overdue tasks"]')?.textContent).toContain('Late');
    expect(review.querySelector('[aria-label="Tasks without a date"]')?.textContent).toContain('Needs a date');
    const week = review.querySelector('[aria-label="Tasks due in the next 7 days"]')!;
    expect(week.textContent).toContain('First day');
    expect(week.textContent).toContain('Seventh day');
    const recent = review.querySelector('[aria-label="Notes changed in the last 7 days"]')!;
    expect(recent.textContent).toContain('Recent ideas');
    expect(recent.textContent).not.toContain('Reading');
    const reminders = review.querySelector('[aria-label="Reminders due or in the next 7 days"]')!;
    expect(reminders.querySelector('button')?.textContent).toMatch(/Still due.*Reading/);
    for (const title of ['Call back', 'Snoozed', 'Next repeat']) expect(reminders.textContent).toContain(title);
    expect(review.textContent).not.toMatch(/Eighth day|Already done|Finished|Not this week/);
    expect(call).not.toHaveBeenCalled();
    recent.querySelector('button')!.click();
    await flushPromises();
    expect(wrapper.get<HTMLInputElement>('[aria-label="Title"]').element.value).toBe('Recent ideas');
  } finally {
    alerts.value = [];
  }
});
it('marks an incomplete weekly review and still shows the tasks it could read', async () => {
  const original = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    if (name === 'notebook' && args.ask.act === 'list') return { notes, deleted: [], unread: 1 };
    return original(name, args);
  });
  await setup();
  await press('Board');
  await press('Weekly review');
  const review = document.querySelector('[role="dialog"]')!;
  expect(review.querySelector('[role="status"]')?.textContent).toMatch(/Some notes could not be checked/);
  expect(review.textContent).toContain('Read the chapter');
});
it('previews imported notes, skipped items and pictures, then asks explicitly before import and before undo', async () => {
  const real = call.getMockImplementation()!;
  const inside: { name: string; handle: string }[] = [];
  call.mockImplementation(async (name, args) => {
    if (name === 'pickFiles') return [{ name: 'Notes.zip', handle: 'opaque' }];
    if (name === 'pickInputFolder') {
      expect(args.only).toEqual(expect.arrayContaining(['docx', 'enex', 'json', 'zip']));
      if (!inside.length) throw new AppError({ code: 'unsupportedFormat', what: '' });
      return inside;
    }
    const act = args?.ask?.act;
    if (act === 'previewImport')
      return {
        token: 'preview',
        notes: [{ title: 'Project', pictures: 2, tags: ['Draft'], modified: 1700000000000, links: 1 }],
        skipped: ['Broken note'],
      };
    if (act === 'import') return { token: 'batch', count: 1 };
    if (act === 'undoImport') return 1;
    return real(name, args);
  });
  await setup();
  await press('File');
  await press('Import notes…');
  for (const kind of ['Word', 'Excel', 'PowerPoint', 'PDF', 'HTML', 'text', 'CSV', 'Markdown', 'Notion', 'Keep', 'ENEX', 'ZIP'])
    expect(wrapper.get('[role="dialog"]').text()).toContain(kind);
  await press('Choose files');
  expect(wrapper.get('[role="dialog"]').text()).toContain('Project');
  await press('Cancel');
  await press('File');
  await press('Import notes…');
  await press('Choose a folder');
  expect(wrapper.get('[role="alert"]').text()).toContain('no files that can become notes');
  inside.push({ name: 'Tea.DOCX', handle: 'tea' });
  await press('Choose a folder');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'previewImport', handles: ['tea'] } });
  expect(wrapper.get('[role="dialog"]').text()).toContain('Broken note');
  expect(wrapper.get('[role="dialog"]').text()).toContain('2 pictures');
  expect(call).not.toHaveBeenCalledWith('notebook', { ask: { act: 'import', token: 'preview' } });
  await press('Import 1 note');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'import', token: 'preview' } });
  await press('Undo import');
  expect(call).not.toHaveBeenCalledWith('notebook', { ask: { act: 'undoImport', token: 'batch' } });
  await press('Remove imported notes');
  expect(call).toHaveBeenCalledWith('notebook', { ask: { act: 'undoImport', token: 'batch' } });
});
it('says what was left out when dropped files become notes of their own', async () => {
  const real = call.getMockImplementation()!;
  let made = 1;
  call.mockImplementation(async (name, args) => {
    const act = args?.ask?.act;
    if (act === 'previewImport')
      return { token: 't', notes: Array(made).fill({ title: 'Tea' }), skipped: ['Old.docx: This file is damaged.', 'x.bin'] };
    if (act === 'import') return { token: 'batch', count: made };
    return real(name, args);
  });
  await setup();
  const drop = async () => {
    dropped.value!(['Tea.txt', 'Old.docx'].map((n) => ({ name: n, handle: n, bytes: 1 }) as unknown as OpenedFile));
    await flushPromises();
    const each = [...document.querySelectorAll<HTMLElement>('[role="dialog"] button')].find((b) =>
      b.textContent!.startsWith('One note for each file'),
    )!;
    each.click();
    await flushPromises();
  };
  await drop();
  expect(wrapper.text()).toContain('Added 1 note.');
  expect(wrapper.text()).toContain('Left out: Old.docx: This file is damaged. x.bin.');
  made = 0;
  call.mockClear();
  await drop();
  expect(wrapper.text()).toContain('No note was added. Old.docx: This file is damaged. x.bin.');
  expect(call).not.toHaveBeenCalledWith('notebook', { ask: { act: 'import', token: 't' } });
});
it('previews note replacements without touching code, picture addresses or link targets, then undoes once', async () => {
  const original =
    '# Tea\r\n\r\n**tea** and `tea` [tea](tea.md) ![tea](assets/tea.png)\r\n\r\n> ~~~\r\n> tea\r\n> ~~~\r\n    tea\r\n\r\n>     tea';
  notes[0]!.text = original;
  await setup();
  const field = wrapper.get('textarea');
  field.element.focus();
  await field.trigger('keydown', { key: 'f', ctrlKey: true });
  await flushPromises();
  const find = wrapper.get<HTMLInputElement>('[aria-label="Find in note"]');
  expect(document.activeElement).toBe(find.element);
  await find.setValue('tea');
  await wrapper.get('[aria-label="Replace with"]').setValue('mint');
  await press('Preview replacements');
  expect(wrapper.get('[aria-label="Changes"]').text()).toContain('**mint** and `tea` [mint](tea.md)');
  expect(notes[0]!.text).toBe(original);
  expect(call.mock.calls.some(([, a]) => a?.ask?.act === 'save')).toBe(false);
  await press('Replace 3');
  expect(document.activeElement).toBe(field.element);
  const changed = original.replace('# Tea', '# mint').replace('**tea**', '**mint**').replace('[tea]', '[mint]');
  expect(field.element.value).toBe(changed.replaceAll('\r\n', '\n'));
  await press('Save');
  await vi.waitFor(() => expect(notes[0]!.text).toBe(changed));
  await press('Undo');
  expect(field.element.value).toBe(original.replaceAll('\r\n', '\n'));
});

it('keeps focus in the preview and can replace only the next occurrence on the same line', async () => {
  notes[0]!.text = 'tea tea tea';
  await setup();
  await press('Edit');
  await press('Find and replace in note');
  await wrapper.get('[aria-label="Find in note"]').setValue('tea');
  await wrapper.get('[aria-label="Replace with"]').setValue('water');
  await press('Next match');
  await press('Preview one');
  expect(wrapper.get('[role="dialog"]').element.contains(document.activeElement)).toBe(true);
  expect(wrapper.get('[aria-label="Changes"]').text()).toContain('tea water tea');
  await press('Back');
  expect(document.activeElement).toBe(wrapper.get('[aria-label="Find in note"]').element);
  await press('Preview one');
  await press('Replace 1');
  expect(wrapper.get('textarea').element.value).toBe('tea water tea');
});

it('collapses a heading branch and jumps to a nested heading by source position', async () => {
  const text = '# Trip\n\n## Day one\n\n# Return';
  notes[0]!.text = text;
  const real = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    const answer = await real(name, args);
    if (name === 'markdown' && args.ask.act === 'new')
      answer.frame.headings = ['Trip', 'Day one', 'Return'].map((words, id) => ({
        id,
        words,
        level: id === 1 ? 2 : 1,
        start: text.indexOf(words) - (id === 1 ? 3 : 2),
      }));
    return answer;
  });
  await setup();
  await press('View');
  await press('Note outline');
  await press('Collapse Trip');
  expect(wrapper.get('[aria-label="Note headings"]').text()).not.toContain('Day one');
  expect(wrapper.get('[aria-label="Note headings"]').text()).toContain('Return');
  await press('Expand Trip');
  await press('Day one');
  const field = wrapper.get('textarea').element;
  expect(document.activeElement).toBe(field);
  expect(field.selectionStart).toBe(text.indexOf('##'));
});

it('previews history without writing and restores an older body using the live revision', async () => {
  const real = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    const ask = args?.ask;
    if (ask?.act === 'versions') return [{ key: 'old', title: 'Earlier title', modified: 1700000000000 }];
    if (ask?.act === 'readVersion') return { ...notes[0], id: 'a', text: 'Earlier version', revision: 'earlier' };
    return real(name, args);
  });
  await setup();
  const current = notes[0]!;
  await press('File');
  await press('Version history');
  expect(wrapper.get('[role="dialog"]').text()).toContain('Earlier version');
  expect(notes[0]).toBe(current);
  await press('Restore this version');
  expect(call).toHaveBeenCalledWith('notebook', {
    ask: { act: 'save', note: expect.objectContaining({ id: current.id, revision: current.revision, text: 'Earlier version' }) },
  });
  expect(wrapper.get('textarea').element).toHaveProperty('value', 'Earlier version');
});
async function historyWithParagraphs() {
  const current = 'Keep\r\n\r\n```\r\nSample\r\n\r\nCode\r\n```\r\n\r\nNew words\r\n\r\nEnd';
  const earlier = 'Other start\n\nOld **words**\non two lines\n\nOther end';
  notes[0]!.text = current;
  const real = call.getMockImplementation()!;
  call.mockImplementation(async (name, args) => {
    if (args?.ask?.act === 'versions') return [{ key: 'old', title: 'Old', modified: 1700000000000 }];
    if (args?.ask?.act === 'readVersion') return { ...notes[0], title: 'Old', text: earlier, revision: 'earlier' };
    return real(name, args);
  });
  await setup();
  await press('File');
  await press('Version history');
  return { current, earlier };
}
it('compares versions and restores only the chosen paragraph with one Undo', async () => {
  const { current, earlier } = await historyWithParagraphs();
  expect(wrapper.get('[aria-label="Version preview"]').text()).toContain('Other start');
  expect(wrapper.get('[aria-label="Current text"]').text()).toContain('New words');
  const target = wrapper.get('select[aria-label="Current paragraph"]');
  expect(target.text()).not.toContain('Sample');
  expect(target.text()).not.toContain('Code');
  await wrapper.get('select[aria-label="Earlier paragraph"]').setValue('1');
  await target.setValue('1');
  expect(notes[0]!.text).toBe(current);
  await press('Restore paragraph');
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false);
  await press('Save');
  await vi.waitFor(() =>
    expect(notes[0]!.text).toBe(current.replace('New words', earlier.split('\n\n')[1]!.replace('\n', '\r\n'))),
  );
  expect(notes[0]!.title).toBe('Reading');
  await press('Undo');
  await press('Save');
  await vi.waitFor(() => expect(notes[0]!.text).toBe(current));
});
it('makes a new note from an earlier version without replacing the original', async () => {
  const { current, earlier } = await historyWithParagraphs();
  await press('Restore as new note');
  expect(notes[0]).toMatchObject({ id: 'created', text: earlier });
  expect(notes[1]).toMatchObject({ id: 'a', text: current, revision: 'r1' });
  expect(wrapper.get('textarea').element.value).toBe(earlier);
});
it('refuses a paragraph replacement after an outside change', async () => {
  const { current } = await historyWithParagraphs();
  await wrapper.get('select[aria-label="Earlier paragraph"]').setValue('1');
  await wrapper.get('select[aria-label="Current paragraph"]').setValue('1');
  notes[0] = { ...notes[0]!, revision: 'outside', text: 'Another version' };
  await press('Restore paragraph');
  expect(wrapper.get('[role="alert"]').text()).toContain('changed');
  expect(wrapper.get('textarea').element.value).toBe(current.replaceAll('\r\n', '\n'));
  expect(notes[0]!.text).toBe('Another version');
});
it('undoes then redoes a board move and refuses to redo over a changed file', async () => {
  await setup();
  await press('Board');
  await wrapper.get('[aria-label="Read the chapter"]').trigger('keydown', { key: 'ArrowRight' });
  await flushPromises();
  expect(notes[0]!.text).toContain('@doing');
  await press('Undo task change');
  expect(notes[0]!.text).not.toContain('@doing');
  await press('Redo task change');
  expect(notes[0]!.text).toContain('@doing');
  await press('Undo task change');
  notes[0] = { ...notes[0]!, revision: 'outside', text: 'Keep my changes' };
  await press('Redo task change');
  expect(notes[0]!.text).toBe('Keep my changes');
  expect(wrapper.text()).toContain('This note has changed');
});
it('keeps imported tag names and offers an explicit choice for a pasted table', async () => {
  notes[0] = { ...notes[0]!, tags: ['North, west', 'test'] };
  await setup();
  await press('Organize note');
  await wrapper.get('[role="dialog"] input').setValue('Learning');
  await wrapper.get('[role="dialog"] form').trigger('submit');
  await flushPromises();
  expect(notes[0]!.tags).toEqual(['North, west', 'test', 'folder/Learning']);
  const text = 'Name\tAge\nSky\t7';
  await wrapper.get('textarea').trigger('paste', { clipboardData: { files: [], getData: () => text } });
  await flushPromises();
  expect(wrapper.get('[role="dialog"]').text()).toContain('Paste as a table');
  await press('Paste as text');
  expect(wrapper.get<HTMLTextAreaElement>('textarea').element.value).toContain(text);
});
