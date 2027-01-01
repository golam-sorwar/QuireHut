import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import Letters from '@/words/Letters.vue';
import { plainPaper } from '@/words/paper';
import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';
import type { OpenedFile } from '@/bindings/OpenedFile';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const person = { text: 'Dear {{Name}}', locked: false };
const sheet = { name: 'Class.xlsx', handle: 'list', revision: 'saved' } as OpenedFile;
async function setup() {
  let finish = () => {};
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickFiles') return [sheet];
    if (op === 'pickSave') return { grant: 'zip' };
    if (args.kind === 'words.list')
      return {
        listRevision: 'list-token',
        headers: ['Name', 'ID'],
        sheets: ['A', 'B'],
        sheet: args.params.sheet ?? 'A',
        count: 2,
        warnings: [],
        recipients: [
          { sourceRow: 2, name: 'Anne', id: '0007', hidden: false },
          { sourceRow: 3, name: 'Bob', id: '', hidden: false },
        ],
        hiddenColumns: [],
      };
    if (args.kind === 'words.preview')
      return [
        { sourceRow: 2, lines: ['Dear Anne 0007'], missing: [], omitted: [], name: '0001-Anne.docx' },
        { sourceRow: 3, lines: ['Dear Bob'], missing: ['ID'], omitted: [2], name: '0002-Bob.docx' },
      ];
    if (args.kind === 'words.letters')
      return new Promise((_resolve, reject) => {
        finish = () => reject({ code: 'cancelled' });
      });
    if (args.kind === 'devtools.cancelSheet') {
      finish();
      return true;
    }
  });
  const ui = mount(Letters, {
    props: { blocks: [person], index: 0, file: { handle: 'doc', name: 'form.docx' } as OpenedFile, revision: 'form-token' },
  });
  const action = async (label: string) => {
    const b = ui.findAll('button').find((v) => v.text() === label);
    expect(b, label).toBeDefined();
    await b!.trigger('click');
    await flushPromises();
  };
  await action('Choose spreadsheet');
  return { ui, action };
}
it('passes the same letterhead and styled paragraphs to preview and output, and resets when the design changes', async () => {
  const { ui, action } = await setup();
  const paper = { ...plainPaper(), width: 13320, height: 9720, left: 900 };
  const logo = { text: '', locked: false, picture: { data: 'png', width: 96, description: 'Club logo' }, paper };
  const blocks = [logo, { ...person, format: { bold: true } }];
  await ui.setProps({ blocks });
  await action('Preview letters');
  await ui.get('input[aria-label="Continue with missing values"]').setValue(true);
  await action('Create 2 letters');
  for (const kind of ['words.preview', 'words.letters'])
    expect(call).toHaveBeenCalledWith('runTool', expect.objectContaining({ kind, params: expect.objectContaining({ blocks }) }));
  await action('Cancel');
  await ui.setProps({ blocks: [{ ...logo, paper: { ...paper, left: 720 } }, person] });
  expect(ui.text()).not.toContain('Create 2 letters');
  expect(ui.text()).not.toContain('Formatting, tables, pictures');
  ui.unmount();
});

it('inserts a field at the caret and invalidates previews on a sheet switch', async () => {
  const { ui, action } = await setup();
  const text = ui.get('textarea[aria-label="Letter paragraph"]').element as HTMLTextAreaElement;
  text.setSelectionRange(0, 0);
  await action('ID');
  expect(ui.emitted('change')?.[0]).toEqual([0, '{{ID}}Dear {{Name}}']);
  await action('Preview letters');
  expect(ui.text()).toContain('Dear Anne 0007');
  await action('Next');
  expect(ui.text()).toContain('Dear Bob');
  await ui.get('select[aria-label="Sheet"]').setValue('B');
  await flushPromises();
  expect(ui.text()).not.toContain('Dear Bob');
  ui.unmount();
});
it('lists missing values, checks both source revisions and cancels the real worker job', async () => {
  const { ui, action } = await setup();
  await ui.get('select[aria-label="Output"]').setValue('separate');
  await action('Preview letters');
  expect(ui.text()).toContain('Row 3');
  const save = () => ui.findAll('button').find((v) => v.text() === 'Create 2 letters')!;
  expect(save().attributes('disabled')).toBeDefined();
  await ui.get('input[aria-label="Continue with missing values"]').setValue(true);
  await action('Create 2 letters');
  expect(call).toHaveBeenCalledWith('pickSave', { name: 'Letters.zip' });
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'words.letters',
      handles: ['doc', 'list'],
      saveGrant: 'zip',
      params: expect.objectContaining({ revision: 'form-token', listRevision: 'list-token', layout: 'separate' }),
    }),
  );
  await action('Cancel');
  expect(call).toHaveBeenCalledWith('runTool', { kind: 'devtools.cancelSheet', handles: [], params: { job: 'zip' } });
  ui.unmount();
});

async function classroom(rows?: number[], direct = false) {
  const recipients = Array.from({ length: 30 }, (_, i) => ({
    sourceRow: i + 2,
    name: i === 1 ? 'student 1' : `Student ${i + 1}`,
    id: String(i + 1).padStart(4, '0'),
    hidden: i === 29,
  }));
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickFiles') return [sheet];
    if (op === 'pickSave') return { grant: 'output' };
    if (args.kind === 'words.list')
      return {
        listRevision: 'list-token',
        headers: ['Name', 'ID', 'Address'],
        sheets: ['A', 'B'],
        sheet: args.params.sheet ?? 'A',
        count: recipients.length,
        warnings: [],
        recipients,
        hiddenColumns: ['Address'],
      };
    if (args.kind === 'words.preview')
      return (args.params.sourceRows ?? recipients.map((r) => r.sourceRow)).map((sourceRow: number) => {
        const missing = [5, 18, 23].includes(sourceRow);
        return {
          sourceRow,
          lines: [`Dear ${recipients[sourceRow - 2]?.name}`],
          missing: missing ? ['Address'] : [],
          omitted: missing ? [2] : [],
          name: 'letter.docx',
        };
      });
    if (args.kind === 'words.letters') return { count: args.params.sourceRows.length, warnings: [] };
  });
  const ui = mount(Letters, {
    props: {
      blocks: [person, { text: 'To {{Address}}', locked: false }],
      index: 0,
      revision: '',
      initial: direct ? undefined : sheet,
      initialScope: direct ? undefined : { sheet: 'B', rows },
    },
  });
  const action = async (label: string) => {
    const b = ui.findAll('button').find((v) => v.text() === label);
    expect(b, label).toBeDefined();
    await b!.trigger('click');
    await flushPromises();
  };
  if (direct) await action('Choose spreadsheet');
  else await flushPromises();
  return { ui, action };
}

it('keeps the chosen sheet, physical row order and exactly the 13 reviewed recipients when saving', async () => {
  const rows = [23, 18, 5, 2, 3, 4, 6, 8, 9, 11, 12, 14, 16, 17, 21, 24];
  const { ui, action } = await classroom(rows);
  await action('Preview letters');
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({ kind: 'words.preview', params: expect.objectContaining({ sheet: 'B', sourceRows: rows }) }),
  );
  expect(ui.findAll('tbody tr')).toHaveLength(16);
  expect(ui.text()).toContain('Hidden columns used: Address');
  expect(ui.text()).toContain('Omitted paragraphs: 2');
  await ui.get('select[aria-label="Recipient status"]').setValue('review');
  expect(ui.findAll('tbody tr')).toHaveLength(5);
  expect(ui.text()).toContain('Possible duplicate');
  for (const row of [5, 18, 23]) await ui.get(`input[aria-label="Include row ${row}"]`).setValue(false);
  await ui.get('select[aria-label="Recipient status"]').setValue('ready');
  expect(ui.findAll('tbody tr')).toHaveLength(11);
  await action('Create 13 letters');
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'words.letters',
      params: expect.objectContaining({ sheet: 'B', sourceRows: rows.slice(3), listRevision: 'list-token', allowMissing: false }),
    }),
  );
  expect(ui.text()).toContain('Saved 13 letters');
  ui.unmount();
});

it('starts hidden rows unticked on direct import and preserves exclusions through preview changes', async () => {
  const { ui, action } = await classroom(undefined, true);
  await action('Preview letters');
  const include = (row: number) => ui.get<HTMLInputElement>(`input[aria-label="Include row ${row}"]`);
  expect(include(31).element.checked).toBe(false);
  await include(31).setValue(true);
  await include(2).setValue(false);
  await ui.get('select[aria-label="Letter format"]').setValue('pdf');
  await action('Preview letters');
  expect(include(31).element.checked).toBe(true);
  expect(include(2).element.checked).toBe(false);
  ui.unmount();
});

it('allows an explicit whole-sheet choice, including hidden rows, without changing the current sheet', async () => {
  const { ui, action } = await classroom();
  await action('Preview letters');
  expect(ui.get<HTMLInputElement>('input[aria-label="Include row 31"]').element.checked).toBe(true);
  expect(ui.text()).toContain('30 of 30 included');
  expect(ui.text()).toContain('Sheet: B');
  expect(ui.find('select[aria-label="Sheet"]').exists()).toBe(false);
  ui.unmount();
});

it('ignores a delayed preview after the spreadsheet revision changes', async () => {
  const { ui, action } = await classroom([2]);
  call.mockImplementationOnce(async () => {
    await ui.setProps({ initial: { ...sheet, revision: 'changed' } });
    return [{ sourceRow: 2, lines: ['Stale text'], missing: [], omitted: [], name: 'letter.docx' }];
  });
  await action('Preview letters');
  expect(ui.text()).not.toContain('Stale text');
  expect(ui.text()).toContain('The source changed');
  expect(ui.text()).not.toContain('Create 1 letter');
  ui.unmount();
});

it('requires another review after the worker detects a changed source on save', async () => {
  const { ui, action } = await classroom([2]);
  await action('Preview letters');
  call.mockResolvedValueOnce({ grant: 'output' }).mockRejectedValueOnce({ code: 'inputChanged' });
  await action('Create 1 letter');
  expect(ui.text()).toContain('The source changed');
  expect(ui.text()).not.toContain('Create 1 letter');
  expect(ui.text()).not.toContain('Saved 1 letter');
  ui.unmount();
});

it('refuses a preview with different row identities, even when its length is unchanged', async () => {
  const { ui, action } = await classroom([2]);
  call.mockResolvedValueOnce([{ sourceRow: 3, lines: ['Other letter'], missing: [], omitted: [], name: 'letter.docx' }]);
  await action('Preview letters');
  expect(ui.text()).toContain('Choose the rows again');
  expect(ui.text()).not.toContain('Other letter');
  ui.unmount();
});

it('requires an empty letter to be excluded even when the person accepted other missing fields', async () => {
  const { ui, action } = await classroom([2, 3]);
  call.mockResolvedValueOnce([
    { sourceRow: 2, lines: [], missing: ['Name'], omitted: [1], name: 'empty.docx' },
    { sourceRow: 3, lines: ['Dear student'], missing: ['Address'], omitted: [2], name: 'other.docx' },
  ]);
  await action('Preview letters');
  const save = () => ui.get('button.primary');
  expect(save().attributes('disabled')).toBeDefined();
  await ui.get('input[aria-label="Include row 2"]').setValue(false);
  await ui.get('input[aria-label="Continue with missing values"]').setValue(true);
  expect(save().attributes('disabled')).toBeUndefined();
  await ui.get('input[aria-label="Include row 2"]').setValue(true);
  expect(save().attributes('disabled')).toBeDefined();
  ui.unmount();
});

it.each([[], [3, 3], [1, 2], [3, 99]].map((rows) => ({ rows })))(
  'refuses a mismatched scope instead of using all rows: $rows',
  async ({ rows }) => {
    const { ui } = await classroom(rows);
    expect(ui.text()).toContain('Choose the rows again');
    expect(ui.text()).not.toContain('Preview letters');
    ui.unmount();
  },
);

it('does not save a changed template while the destination picker is open', async () => {
  const { ui, action } = await classroom([2]);
  await action('Preview letters');
  call.mockImplementationOnce(async () => {
    await ui.setProps({ revision: 'new' });
    return { grant: 'output' };
  });
  await action('Create 1 letter');
  expect(call.mock.calls.some(([, args]) => args.kind === 'words.letters')).toBe(false);
  ui.unmount();
});

it('sets and removes a literal paragraph condition, including hidden fields in the warning and both requests', async () => {
  const { ui, action } = await classroom([2]);
  await ui.setProps({ blocks: [person] });
  await action('Preview letters');
  await ui.get('[aria-label="Condition column"]').setValue('Address');
  await ui.get('[aria-label="Condition comparison"]').setValue('unless');
  const value = ui.get('[aria-label="Condition value"]');
  await value.setValue('{{ID}}');
  expect(ui.get('[aria-label="Condition value"]').attributes('maxlength')).toBe('128');
  expect(
    ui
      .findAll('button')
      .find((b) => b.text() === 'Set condition')!
      .attributes('disabled'),
  ).toBeDefined();
  await value.setValue('Dublin');
  await action('Set condition');
  const text = '{{#unless {Address}=Dublin}}Dear {{Name}}';
  expect(ui.emitted('change')?.[0]).toEqual([0, text]);
  await ui.setProps({ blocks: [{ ...person, text }] });
  expect(ui.text()).toContain('Hidden columns used: Address');
  expect(ui.text()).not.toContain('Create 1 letter');
  await action('Preview letters');
  await action('Create 1 letter');
  for (const kind of ['words.preview', 'words.letters'])
    expect(call).toHaveBeenCalledWith(
      'runTool',
      expect.objectContaining({ kind, params: expect.objectContaining({ blocks: [{ ...person, text }] }) }),
    );
  expect(ui.text()).not.toContain('Review reminder');
  await action('Remove condition');
  expect(ui.emitted('change')?.[1]).toEqual([0, person.text]);
  ui.unmount();
});

async function omitted(rows = [2, 5, 18, 23]) {
  const result = await classroom(rows);
  await result.action('Preview letters');
  for (const r of [5, 18, 23]) await result.ui.get(`input[aria-label="Include row ${r}"]`).setValue(false);
  expect(result.ui.text()).not.toContain('Review reminder');
  await result.action('Create 1 letter');
  expect(call.mock.calls.some(([op]) => op === 'notebook' || op === 'reminders')).toBe(false);
  return result;
}

function notebook(failOnce = false) {
  const notes: NoteFile[] = [],
    reminders: Reminder[] = [];
  const handle = async (
    op: string,
    { ask }: { ask: { act: string; note: NoteFile; reminder: Reminder; query: string; id: string } },
  ) => {
    if (op === 'notebook') {
      if (ask.act === 'list') return { notes, deleted: [] };
      if (ask.act === 'search') return { notes: notes.filter((n) => n.text.includes(ask.query)), deleted: [] };
      if (ask.act === 'read') return notes.find((n) => n.id === ask.id);
      if (ask.act === 'save') {
        const saved = { ...ask.note, id: 'new', revision: 'saved' };
        notes.push(saved);
        return saved;
      }
    }
    if (op === 'reminders' && ask.act === 'list') return reminders;
    if (op === 'reminders' && ask.act === 'save') {
      if (failOnce) {
        failOnce = false;
        throw new Error('No space');
      }
      reminders.push(ask.reminder);
      return ask.reminder;
    }
    throw new Error('Unexpected request');
  };
  call.mockImplementation(handle);
  return { notes, reminders, handle };
}

it('reviews one private task after saving and never duplicates it when the same omissions return in another order', async () => {
  const { ui, action } = await omitted();
  const { notes, reminders, handle } = notebook();
  await action('Review reminder');
  expect(ui.text()).toContain('Rows: 5, 18, 23');
  await action('Cancel');
  expect(notes).toHaveLength(0);
  expect(reminders).toHaveLength(0);
  await action('Review reminder');
  await ui.get('[aria-label="Reminder date"]').setValue('2099-02-03');
  await Promise.all([action('Save reminder'), action('Save reminder')]);
  await vi.waitFor(() => expect(ui.text()).toContain('Reminder saved'));
  expect(notes).toHaveLength(1);
  expect(reminders).toHaveLength(1);
  expect(reminders[0]).toMatchObject({
    title: 'Follow up on 3 omitted recipients',
    date: '2099-02-03',
    repeat: 'once',
    note: 'new',
  });
  expect(reminders[0]!.id).toMatch(/^task-line-[0-9a-f-]{36}$/);
  expect(notes[0]!.text.trim()).toBe(`- [ ] Follow up on 3 omitted recipients 2099-02-03 @id:${reminders[0]!.id.slice(10)}`);
  expect(notes[0]!.links).toEqual([]);
  expect(JSON.stringify([notes, reminders])).not.toMatch(/Student|Class.xlsx|Address|list-token|Rows:/i);
  ui.unmount();
  const again = await omitted([23, 18, 2, 5]);
  call.mockImplementation(handle);
  await again.action('Review reminder');
  await again.action('Save reminder');
  await vi.waitFor(() => expect(again.ui.text()).toContain('already'));
  expect(notes).toHaveLength(1);
  expect(reminders).toHaveLength(1);
  again.ui.unmount();
});

it('retries a failed reminder without adding a second task and drops the offer after another selection', async () => {
  const { ui, action } = await omitted();
  const { notes, reminders } = notebook(true);
  await action('Review reminder');
  await action('Save reminder');
  await vi.waitFor(() => expect(ui.text()).toContain('The task was saved'));
  expect(notes).toHaveLength(1);
  expect(reminders).toHaveLength(0);
  await action('Save reminder');
  await vi.waitFor(() => expect(ui.text()).toContain('Reminder saved'));
  expect(notes).toHaveLength(1);
  expect(reminders).toHaveLength(1);
  await ui.get('input[aria-label="Include row 5"]').setValue(true);
  expect(ui.text()).not.toContain('Reminder saved');
  expect(ui.text()).not.toContain('Review reminder');
  ui.unmount();
});

it('does not attach a reminder to a changed or copied task on retry', async () => {
  const { ui, action } = await omitted();
  const { notes, reminders } = notebook(true);
  await action('Review reminder');
  await action('Save reminder');
  await vi.waitFor(() => expect(ui.text()).toContain('The task was saved'));
  notes[0]!.text = notes[0]!.text.replace('[ ]', '[x]');
  await action('Save reminder');
  await vi.waitFor(() => expect(ui.text()).toContain('The task has changed'));
  notes.push({ ...notes[0]!, id: 'copy' });
  await action('Save reminder');
  await vi.waitFor(() => expect(ui.text()).toContain('Could not rule out another task'));
  expect(notes).toHaveLength(2);
  expect(reminders).toHaveLength(0);
  ui.unmount();
});

it('does not write a task if the reviewed source changes while looking for duplicates', async () => {
  const { ui, action } = await omitted();
  const { notes, reminders, handle } = notebook();
  call.mockImplementation(async (op, args) => {
    if (args.ask.act === 'search') await ui.setProps({ initial: { ...sheet, revision: 'new' } });
    return handle(op, args);
  });
  await action('Review reminder');
  await action('Save reminder');
  await vi.waitFor(() => expect(ui.text()).toContain('The source changed'));
  expect(notes).toHaveLength(0);
  expect(reminders).toHaveLength(0);
  ui.unmount();
});

/** Three people. `answer` says what becomes of each letter. */
async function each(layout: string, answer: (args: { kind: string; params: Record<string, unknown> }) => unknown) {
  const { ui, action } = await classroom([2, 3, 4]);
  const usual = call.getMockImplementation()!;
  call.mockImplementation(async (op, args) => {
    if (op === 'pickFolder') return { grant: 'folder', name: 'Out', folder: true };
    if (op === 'pickFiles') return [{ name: 'Letters.zip', handle: 'earlier' }];
    if (args.kind === 'words.preview')
      return (args.params.sourceRows as number[]).map((sourceRow) => ({
        sourceRow,
        lines: ['Dear'],
        missing: [],
        omitted: [],
        name: `000${sourceRow - 1}-S.docx`,
      }));
    return (await answer(args)) ?? usual(op, args);
  });
  await ui.get('select[aria-label="Output"]').setValue(layout);
  await action('Preview letters');
  return { ui, action };
}

it('makes only the letters that failed again, in the same folder, and offers nobody twice', async () => {
  let full = true;
  const asked: unknown[] = [];
  const { ui, action } = await each('folder', ({ kind, params }) => {
    if (kind !== 'words.draft') return;
    asked.push(params);
    if (full && params.name === '0002-S.docx') throw { code: 'invalidRequest', detail: 'No room.' };
    return { state: params.name === '0001-S.docx' ? 'kept' : 'saved', warnings: [] };
  });
  await action('Create 3 letters');
  expect(asked).toHaveLength(3);
  expect(asked[1]).toMatchObject({
    act: 'letter',
    grant: 'folder',
    letter: { sourceRows: [3], layout: 'separate', field: 'Name', listRevision: 'list-token' },
  });
  const results = () => ui.get('[aria-label="Results"]').text();
  expect(results()).toContain('2 of 3 letters are in the folder');
  expect(results()).toContain('Already there');
  expect(results()).toContain('Failed');
  expect(ui.text()).toContain('Saved 1 letter. 1 was there already and stays as before. 1 failed.');
  expect(ui.text()).toContain('Review reminder');
  full = false;
  await action('Retry 1 missing');
  expect(asked).toHaveLength(4);
  expect(asked[3]).toMatchObject({ grant: 'folder', name: '0002-S.docx' });
  expect(call.mock.calls.filter(([op]) => op === 'pickFolder')).toHaveLength(1);
  expect(results()).toContain('3 of 3 letters are in the folder');
  expect(ui.text()).not.toContain('Review reminder');
  ui.unmount();
});

it('does not count a file of somebody else as the letter of a person', async () => {
  const problem = 'Another letter already has this name.';
  const { ui, action } = await each('folder', ({ kind, params }) =>
    kind !== 'words.draft' ? undefined : params.name === '0002-S.docx' ? { state: 'conflict', problem } : { state: 'saved' },
  );
  await action('Create 3 letters');
  const results = ui.get('[aria-label="Results"]').text();
  expect(results).toContain('2 of 3 letters are in the folder');
  expect(results).toContain('Not saved · ' + problem);
  expect(ui.text()).toContain('Saved 2 letters. 1 not saved, because another file has the name.');
  // The person has no letter, and trying again would not change that.
  expect(ui.text()).toContain('Review reminder');
  expect(ui.text()).not.toContain('Retry');
  ui.unmount();
});

it('stops between two letters and says which ones were not started', async () => {
  let stop = async () => {};
  const { ui, action } = await each('folder', async ({ kind }) => {
    if (kind !== 'words.draft') return;
    await stop();
    return { state: 'saved', warnings: [] };
  });
  stop = async () => {
    // The button comes with the next drawing of the page.
    await nextTick();
    await ui
      .findAll('button')
      .find((b) => b.text() === 'Cancel')!
      .trigger('click');
  };
  await action('Create 3 letters');
  expect(ui.text()).toContain('Stopped. Saved 1 letter. 2 not started.');
  expect(ui.text()).toContain('Retry 2 missing');
  ui.unmount();
});

it('goes on with an earlier ZIP, which is only read, and retries from the one it has just saved', async () => {
  const asked: { handles?: string[]; params: Record<string, unknown> }[] = [];
  const { ui, action } = await each('separate', (args) => {
    if (args.kind === 'words.draft') return { handle: 'fresh', name: 'Letters.zip' };
    if (args.kind !== 'words.letters') return;
    asked.push(args);
    const last = asked.length > 1;
    return {
      count: 1,
      warnings: [],
      results: [2, 3, 4].map((sourceRow) => ({
        sourceRow,
        name: `000${sourceRow - 1}-S.docx`,
        state: sourceRow === 2 ? 'kept' : sourceRow === 3 && !last ? 'failed' : last && sourceRow === 4 ? 'kept' : 'saved',
        problem: null,
      })),
    };
  });
  await action('Continue a ZIP');
  expect(asked[0]).toMatchObject({ handles: ['earlier', 'list'], params: { resume: true, sourceRows: [2, 3, 4] } });
  expect(ui.text()).toContain('1 failed');
  await action('Retry 1 missing');
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({ kind: 'words.draft', params: { act: 'saved', grant: 'output' } }),
  );
  expect(asked[1]).toMatchObject({ handles: ['fresh', 'list'], params: { resume: true } });
  expect(ui.text()).toContain('3 of 3 letters');
  ui.unmount();
});
