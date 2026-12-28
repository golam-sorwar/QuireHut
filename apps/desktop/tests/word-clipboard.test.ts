import { expect, it, vi } from 'vitest';
import { pasteBlocks } from '@/words/runs';
import { mount, flushPromises } from '@vue/test-utils';
import WordReview from '@/words/WordReview.vue';
import { savers } from '@/lib/store';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

it('maps Word fragments and nested web styles onto the original clipboard text and line breaks', () => {
  const rows = pasteBlocks(
    'One  two\r\nবাংলা العربية\r\n',
    'Version:1.0\r\n<!--StartFragment--><p class="MsoNormal"><b>One</b>&nbsp; <span style="font-style:italic; font-weight:700;">two</span><o:p></o:p></p><p><u>বাংলা</u> <a href="https://example.org/a?x=3&amp;y=4"><em>العربية</em></a></p><!--EndFragment-->',
  );
  expect(rows.map((b) => b.text)).toEqual(['One  two', 'বাংলা العربية']);
  expect(rows[0]?.runs).toMatchObject([
    { text: 'One', format: { bold: true } },
    { text: '  ' },
    { text: 'two', format: { bold: true, italic: true } },
  ]);
  expect(rows[1]?.runs).toMatchObject([
    { text: 'বাংলা', format: { underline: true } },
    { text: ' ' },
    { text: 'العربية', link: 'https://example.org/a?x=3&y=4', format: { italic: true } },
  ]);
});
it('extracts only visible styles and plain links without attaching resources or running code', () => {
  const fetch = vi.spyOn(globalThis, 'fetch').mockRejectedValue(new Error('No requests allowed'));
  try {
    const html =
      '<style>@import "https://example.invalid/s.css";</style><img src="https://example.invalid/x.png"><script>document.body.id="bad"</script><a target="_blank" rel="noreferrer" onclick="alert(1)" style="background:url(https://example.invalid/b);text-decoration: underline" href="mailto:test@example.org"><strong>Contact</strong></a>';
    const [row] = pasteBlocks('Contact', html);
    expect(row?.runs).toEqual([{ text: 'Contact', format: { bold: true, underline: true }, link: 'mailto:test@example.org' }]);
    expect(document.querySelector('[src*="example.invalid"],[onclick],#bad')).toBeNull();
    expect(fetch).not.toHaveBeenCalled();
  } finally {
    fetch.mockRestore();
  }
});
it('omits unsafe targets and avoids bringing in hidden words, excess markup, or conflicting HTML', () => {
  for (const address of [
    'file:///private/abc',
    'javascript:alert(1)',
    'data:text/plain,value',
    '//example.org/',
    'https://x:y@example.org/',
    'https://foo%40example.org',
    'mailto:test@example.org?subject=secret',
  ]) {
    const [row] = pasteBlocks('Read', '<a href="' + address + '"><b>Read</b></a>');
    expect(row?.runs).toEqual([{ text: 'Read', format: { bold: true } }]);
  }
  const plain = pasteBlocks('Safe');
  for (const html of [
    '<b>Other</b>',
    '<b>Safe</b>hidden',
    '<span>'.repeat(80) + '<b>Safe</b>' + '</span>'.repeat(80),
    '<b>Safe</b>' + ' '.repeat(600000),
  ])
    expect(pasteBlocks('Safe', html)).toEqual(plain);
  expect(pasteBlocks('Code\tAmount\n001\t=1', '<strong>Code Amount 001 =1</strong>')).toEqual(
    pasteBlocks('Code\tAmount\n001\t=1'),
  );
});
it('pastes mixed looks into a selected range and keeps the edit undoable', async () => {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'grant' };
    if (args.kind === 'words.read')
      return { revision: 'check', comments: true, blocks: [{ text: 'Dear friend!', locked: false }] };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'word-paste' }, attachTo: document.body });
  try {
    await flushPromises();
    const target = ui.get('textarea[aria-label="Paragraph 1"]').element as HTMLTextAreaElement;
    target.focus();
    target.setSelectionRange(5, 11);
    const event = new Event('paste', { cancelable: true, bubbles: true });
    Object.defineProperty(event, 'clipboardData', {
      value: { getData: (type: string) => (type === 'text/plain' ? 'library team' : '<strong>library</strong> <i>team</i>') },
    });
    target.dispatchEvent(event);
    await flushPromises();
    expect(event.defaultPrevented).toBe(true);
    expect(ui.get('[aria-label="Paragraph 1"]').text()).toBe('Dear library team!');
    expect(await savers.get('word-paste')?.()).toBe(true);
    expect(call).toHaveBeenCalledWith(
      'runTool',
      expect.objectContaining({
        kind: 'words.save',
        params: expect.objectContaining({
          blocks: [
            expect.objectContaining({
              text: 'Dear library team!',
              runs: expect.arrayContaining([
                expect.objectContaining({ text: 'library', format: { bold: true } }),
                expect.objectContaining({ text: 'team', format: { italic: true } }),
              ]),
            }),
          ],
        }),
      }),
    );
    await ui.get('[aria-label="Paragraph 1"]').trigger('keydown', { key: 'z', ctrlKey: true });
    await flushPromises();
    expect((ui.get('[aria-label="Paragraph 1"]').element as HTMLTextAreaElement).value).toBe('Dear friend!');
  } finally {
    ui.unmount();
  }
});
