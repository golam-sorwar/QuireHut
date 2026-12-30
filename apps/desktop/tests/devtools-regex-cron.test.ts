import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import UtilitiesWorkspace from '@/components/devtools/UtilitiesWorkspace.vue';
import { computeCronNextRuns } from '@/lib/devtools/utilities';
import { explainRegex, testRegexBounded } from '@/lib/regex';

afterEach(() => {
  vi.unstubAllGlobals();
});

it('counts expansions inside literal or escaped named replacement syntax before replacing', () => {
  const text = 'a'.repeat(500_000);
  for (const [pattern, prefix] of [
    ['a+', '$<'],
    ['(?<id>a+)', '$$<'],
  ] as const) {
    const result = testRegexBounded(pattern, text, 'g', 200, prefix + '$&'.repeat(9) + '>');
    expect(result.error).toContain('replacement is too large');
    expect(result.replacement).toBeUndefined();
  }
});

it('refuses a mistyped named replacement instead of silently deleting a match', () => {
  const preview = (replacement: string) => testRegexBounded('(?<id>\\d+)', '42', 'g', 200, replacement);
  for (const bad of ['$<ID>', '$<id', '$<toString>', '$$$<missing>']) {
    expect(preview(bad).error).toContain('named group');
    expect(preview(bad).replacement).toBeUndefined();
  }
  expect(preview('$$<ID>=$<id>').replacement).toBe('$<ID>=42');
});

it('distinguishes escaped dollars from unsupported input expansions and flags from operators', () => {
  for (const marker of ["'", '`']) {
    const result = testRegexBounded('a', 'abc', 'g', 200, '$' + marker);
    expect(result.error).toContain('Prefix and suffix');
    expect(testRegexBounded('a', 'abc', 'g', 200, '$$' + marker).replacement).toBe('$' + marker + 'bc');
  }
  expect(explainRegex('abc', '+')).not.toContain('one or more');
  expect(testRegexBounded('abc', 'abc', '+').ok).toBe(false);
});

it('explains named backreferences and lazy counts without reading names or Unicode escapes as operators', () => {
  const guide = explainRegex(String.raw`(?<$id>\u{1F642}{2,4}?)\k<$id>`, 'u');
  expect(guide).toContain('named group $id');
  expect(guide).toContain(String.raw`\k<$id> — backreference to $id`);
  expect(guide).toContain('{2,4}? — repeat count (lazy)');
  expect(guide).not.toContain('$ — end');
  expect(explainRegex(String.raw`\u{1234}`, 'u')).not.toContain('repeat count');
  expect(explainRegex(String.raw`\u{1234}`, 'g')).toContain('repeat count');
  expect(explainRegex(String.raw`\k<name>`, 'g')).not.toContain('backreference');
});

it('checks the worker result, previews an empty named replacement and drops stale passes on incomplete searches', async () => {
  const search = vi.fn(testRegexBounded);
  vi.stubGlobal(
    'Worker',
    class {
      onmessage?: (event: { data: unknown }) => void;
      postMessage({ pattern, text, flags, replacement }: Record<'pattern' | 'text' | 'flags' | 'replacement', string>) {
        this.onmessage?.({ data: search(pattern, text, flags, 200, replacement) });
      }
      terminate() {}
    },
  );
  const w = mount(UtilitiesWorkspace, { props: { activeMode: 'regex' } });
  const output = () => w.get('[data-testid="preview-output"]').text();
  await w.get('#u04-input').setValue('c');
  await w.get('#u04-pattern').setValue('(?<prefix>b)?c');
  await w.get('input[placeholder*="$<name>"]').setValue('$<prefix>');
  await flushPromises();
  search.mockClear();
  const count = w.get('input[inputmode="numeric"]');
  await count.setValue('1.2');
  expect(output()).toContain('whole number');
  await count.setValue('1');
  await w.get('details .grow-field input').setValue('c');
  expect(search).not.toHaveBeenCalled();
  expect(output()).toContain('2 of 2 passed');
  expect(output()).toContain('prefix=(unmatched)');
  expect(w.get('.replace-box').text()).toContain('Empty text');
  await w.get('.util-row button').trigger('click');
  expect(w.get<HTMLTextAreaElement>('#u04-input').element.value).toBe('');
  await w.get('#u04-input').setValue('c'.repeat(201));
  await flushPromises();
  expect(output()).toContain('Assertions not checked');
  expect(output()).toContain('Shorten the search');
  expect(output()).not.toContain('passed');
  expect(w.find('.replace-box').exists()).toBe(false);
  expect(w.get('.util-row button').attributes('disabled')).toBeDefined();
  w.unmount();
});

it('does not shift seconds into minutes when an individual cron field is cleared or split', async () => {
  const w = mount(UtilitiesWorkspace, { props: { activeMode: 'cron' } });
  const input = w.get<HTMLInputElement>('#u04-cron');
  await input.setValue('10 20 3 * * *');
  const hour = w.findAll('.cron-grid input')[2]!;
  for (const bad of ['', '3 4']) {
    await hour.setValue(bad);
    expect(w.get('[role="alert"]').text()).toContain('one value');
    expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
    expect(input.element.value).toBe('10 20 3 * * *');
  }
  await hour.setValue('4');
  expect(input.element.value).toBe('10 20 4 * * *');
  expect(w.get('[data-testid="preview-output"]').text()).toContain('Second: 10 | Minute: 20 | Hour: 4');
  w.unmount();
});

it('requires a valid reference date and an explicit offset for times, independent of the computer timezone', async () => {
  const w = mount(UtilitiesWorkspace, { props: { activeMode: 'cron' } });
  await w.get('#u04-cron').setValue('30 1 * * *');
  await w.get('[aria-label="Cron timezone"]').setValue('America/New_York');
  await w.get('.dt-actions button[aria-pressed]').trigger('click');
  const reference = w.get('.ref-input');
  for (const bad of ['1', '2025-02-30T00:00Z', '2025-11-02T01:20', '2025-11-02T24:00Z']) {
    await reference.setValue(bad);
    expect(w.get('[role="alert"]').text()).toContain('ISO');
    expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
  }
  await reference.setValue('2025-11-02T01:20:00-05:00');
  const output = w.get('[data-testid="preview-output"]').text();
  expect(output).toContain('2025-11-02T06:30:00.000Z');
  expect(output).not.toContain('2025-11-02T05:30:00.000Z');
  expect(output).toContain('UTC-04:00 and UTC-05:00');
  w.unmount();
});

it('warns about actual skipped and ambiguous occurrences, even when only one run is requested', () => {
  const from = Date.parse('2025-03-09T05:00Z');
  const gap = computeCronNextRuns('10 30 2 * * *', from, 'America/New_York', 1);
  expect(gap.ok && gap.note).toContain('Skipped 2025-03-09 02:30:10');
  const unaffected = computeCronNextRuns('30 3 * * *', from, 'America/New_York', 1);
  expect(unaffected.ok && unaffected.note).not.toMatch(/skip|repeat/i);
  const fold = computeCronNextRuns('45 1 * * *', Date.parse('2025-04-05T14:00Z'), 'Australia/Lord_Howe', 1);
  expect(fold.ok && fold.note).toContain('UTC+11:00 and UTC+10:30');
});

it('does not jump over a run when the clock changes partway through the hour', () => {
  const runs = computeCronNextRuns('50 3 * * *', Date.parse('2025-09-27T12:00Z'), 'Pacific/Chatham', 1);
  expect(runs.ok && runs.runs[0]?.utcIso).toBe('2025-09-27T14:05:00.000Z');
});

it('rejects unsupported schedules and bounds the search for an impossible calendar date', () => {
  for (const expr of ['* * * *', '* * * * * * *', '0 0 0 ? * MON', `*/${'9'.repeat(400)} * * * * *`, '*'.repeat(513)]) {
    expect(computeCronNextRuns(expr).ok).toBe(false);
  }
  expect(computeCronNextRuns('* * * * *', 0, 'No/Such_Zone').ok).toBe(false);
  const impossible = computeCronNextRuns('0 0 31 feb *', Date.parse('2025-01-01T00:00Z'), 'Europe/London');
  expect(impossible.ok && impossible.runs).toEqual([]);
  expect(impossible.ok && impossible.note).toContain('730 days');
});
