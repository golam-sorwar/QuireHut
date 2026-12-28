import { mount, enableAutoUnmount } from '@vue/test-utils';
import { computed, nextTick, ref } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import SelectionMenu from '@/markdown/SelectionMenu.vue';
import RewriteDialog from '@/components/RewriteDialog.vue';
import * as clipboard from '@/lib/clipboard';
import { features } from '@/lib/features';
import { tabVisible } from '@/lib/shortcuts';
import * as writing from '@/lib/writing';
import { Desk } from '@/lib/markdown/desk';
import { markdownSelection } from '@/lib/markdown/rewrite';
import { put } from '@/lib/markdown/text';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';

vi.mock('@/lib/bridge', () => ({ native: false, call: vi.fn(() => new Promise(() => {})) }));
vi.mock('@/lib/store', () => ({ notify: vi.fn(), report: vi.fn(), settings: {} }));
enableAutoUnmount(afterEach);
const request = 'can you please check this payment and let me know before friday';
const suggestion = 'Could you please check this payment and let me know before Friday?';
const original = 'Noor 🌿 বাংলা\n' + request + '\nشكرا María';
function review() {
  const show = ref(true);
  const desk = new Desk({
    session: 's',
    name: 'test.md',
    folder: null,
    text: original,
    saved: true,
    frame: { parts: [], headings: [], diagnostics: [], meta: [], state: { version: 1, lineEnd: '\n' } },
  } as unknown as MarkdownOpened);
  const start = original.indexOf(request);
  desk.selection.value = { start, end: start + request.length };
  const selection = markdownSelection(desk);
  if (typeof selection === 'string') throw new Error(selection);
  const view = mount(RewriteDialog, {
    attachTo: document.body,
    props: { selection },
    global: { provide: { [tabVisible]: computed(() => show.value) } },
  });
  const press = async (name: string) => {
    const button = view.findAll('button').find((b) => b.text() === name);
    if (!button) throw new Error('Missing button ' + name);
    await button.trigger('click');
  };
  return { view, desk, show, press, selection };
}
beforeEach(() => {
  vi.useFakeTimers();
  features.value = {
    browser: 'disabled',
    writing: 'ready',
    guide: 'removed',
    guideBytes: 0,
    guideSourceBytes: 0,
    guideText: null,
    version: '1',
  };
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
  features.value = undefined;
});

describe('Writing Assistant', () => {
  it('reviews only the selected sentence, waits for Generate and replaces exactly one range with an undo', async () => {
    const send = vi.spyOn(writing, 'previewRewrite');
    const { view, desk, press } = await review();
    expect(view.get('[role=dialog]').text()).not.toContain('Noor');
    expect(view.get('[role=dialog]').text()).toContain('English rules only');
    expect(view.get('[role=dialog]').text()).not.toMatch(/demo/i);
    expect(send).not.toHaveBeenCalled();
    await press('Generate');
    expect(send).toHaveBeenCalledOnce();
    expect(send.mock.calls[0]![0]).toEqual({ text: request, action: 'rewrite' });
    await vi.advanceTimersByTimeAsync(1);
    expect(view.get<HTMLTextAreaElement>('[aria-label=Suggestion]').element.value).toBe(suggestion);
    expect(desk.lines.all()).toBe(original);
    await press('Replace');
    expect(desk.lines.all()).toBe(original.replace(request, suggestion));
    await desk.undo();
    expect(desk.lines.all()).toBe(original);
    desk.close();
  });
  it.each(['edit', 'blur', 'disable', 'tab', 'cancel'])(
    'revokes the pending request on %s and leaves the draft alone',
    async (why) => {
      const send = vi.spyOn(writing, 'previewRewrite');
      const { view, desk, show, press } = await review();
      await press('Generate');
      if (why === 'edit') desk.edit(put(0, original.length, 'Changed'));
      if (why === 'blur') window.dispatchEvent(new Event('blur'));
      if (why === 'disable') features.value = { ...features.value!, writing: 'disabled' };
      if (why === 'tab') show.value = false;
      if (why === 'cancel') await press('Cancel');
      await nextTick();
      expect(send.mock.calls[0]![1].aborted).toBe(true);
      await vi.advanceTimersByTimeAsync(1);
      expect(view.find('[aria-label=Suggestion]').exists()).toBe(false);
      expect(desk.lines.all()).toBe(why === 'edit' ? 'Changed' : original);
    },
  );
  it('refuses a stale selection and offers plain text copy without inserting markup', async () => {
    const { view, desk, press } = await review();
    await press('Generate');
    await vi.advanceTimersByTimeAsync(1);
    await view.get('[aria-label=Suggestion]').setValue('Friday');
    expect(view.find('b').exists()).toBe(false);
    desk.selection.value = { start: 0, end: 4 };
    await press('Replace');
    expect(desk.lines.all()).toBe(original);
    expect(view.get('[role=alert]').text()).toContain('Copy');
  });
  it('rejects credentials and oversize passages without truncating them', async () => {
    expect(writing.reviewIssue('password: synthetic')).toMatch(/private/);
    expect(writing.reviewIssue('x'.repeat(writing.selectionLimit + 1))).toMatch(/shorter/);
    expect(writing.changedDetails('€4 due 20/6', '€5 due 26/6')).toEqual(['€4', '€5', '20/6', '26/6']);
    const control = new AbortController();
    const text = 'Éva $123 #AD-22\r\n\r\nবাংলা\nhttps://local.test/friday';
    const result = writing.previewRewrite({ text, action: 'rewrite' }, control.signal);
    await vi.advanceTimersByTimeAsync(1);
    expect(await result).toBe(text);
  });
  it('supports keyboard navigation, Escape and an explicit contextual rewrite action', async () => {
    const { view, selection, desk } = review();
    view.unmount();
    const menu = mount(SelectionMenu, { attachTo: document.body, props: { selection, x: 40, y: 20 } });
    const [rewrite, copy] = menu.findAll('button');
    expect(document.activeElement).toBe(rewrite!.element);
    await rewrite!.trigger('keydown', { key: 'ArrowDown' });
    expect(document.activeElement).toBe(copy!.element);
    await copy!.trigger('keydown', { key: 'Escape' });
    expect(menu.emitted('close')).toEqual([[true]]);
    await rewrite!.trigger('click');
    expect(menu.emitted('rewrite')).toHaveLength(1);
    expect(desk.lines.all()).toBe(original);
    desk.close();
  });
  it('refuses inserting raw markup into the Markdown source', async () => {
    const { view, desk, press } = review();
    await press('Generate');
    await vi.advanceTimersByTimeAsync(1);
    await view.get('[aria-label=Suggestion]').setValue('<a>Friday</a>');
    expect(view.find('a').exists()).toBe(false);
    expect(view.findAll('button').some((b) => b.text() === 'Replace')).toBe(false);
    expect(desk.lines.all()).toBe(original);
    desk.close();
  });
  it('focuses the edited suggestion, copies only that text and dismisses with Escape', async () => {
    const copy = vi.spyOn(clipboard, 'copyText').mockResolvedValue(true);
    const { view, desk, press } = await review();
    const button = view.findAll('button').find((b) => b.text() === 'Generate')!;
    const description = button.attributes('aria-describedby');
    expect(document.getElementById(description!)?.textContent).toContain('Offline');
    await view.get('select').setValue('shorten');
    await press('Generate');
    await vi.advanceTimersByTimeAsync(1);
    const suggestion = view.get<HTMLTextAreaElement>('[aria-label=Suggestion]');
    expect(document.activeElement).toBe(suggestion.element);
    expect(suggestion.element.value).toBe('Please check this payment and let me know before Friday');
    await suggestion.setValue('Please check €45 on Friday.');
    expect(view.get('[aria-label="Details to check"]').text()).toContain('€45');
    await press('Copy');
    expect(copy).toHaveBeenCalledExactlyOnceWith('Please check €45 on Friday.');
    await suggestion.trigger('keydown', { key: 'Escape' });
    expect(view.emitted('close')).toHaveLength(1);
    expect(desk.lines.all()).toBe(original);
  });
  it('shows the copy fallback before a user tries to replace formatted text', async () => {
    const replace = vi.fn();
    const dialog = mount(RewriteDialog, {
      attachTo: document.body,
      props: { selection: { text: request, current: () => true, canReplace: () => false, replace } },
    });
    await dialog.get('button.primary').trigger('click');
    await vi.advanceTimersByTimeAsync(1);
    expect(dialog.text()).toContain('Markdown formatting');
    expect(dialog.findAll('button').map((b) => b.text())).toEqual(['Cancel', 'Try again', 'Copy']);
    expect(replace).not.toHaveBeenCalled();
  });
  it('leaves technical identifiers alone while fixing an ordinary weekday', async () => {
    const controller = new AbortController();
    const result = writing.previewRewrite(
      { text: 'friday.sh PROD-42 issue-friday-001 friday.invoice by friday.', action: 'rewrite' },
      controller.signal,
    );
    await vi.advanceTimersByTimeAsync(1);
    expect(await result).toBe('friday.sh PROD-42 issue-friday-001 friday.invoice by Friday.');
  });
  it('keeps the original and the suggestion available on a clipboard error', async () => {
    vi.spyOn(clipboard, 'copyText').mockRejectedValue(new Error('Denied'));
    const { view, desk, press } = review();
    await press('Generate');
    await vi.advanceTimersByTimeAsync(1);
    await press('Copy');
    expect(view.get('[role=status]').text()).toContain('manually');
    expect(view.get<HTMLTextAreaElement>('[aria-label=Suggestion]').element.value).toBe(suggestion);
    expect(desk.lines.all()).toBe(original);
    desk.close();
  });
  it('offers copy only for selections inside code, links and front matter', () => {
    const text = '---\ntitle: metadata\n---\n\n```js\nconst x = 1;\n```\n\n[link](route) and `literal`';
    const desk = new Desk({
      session: 's',
      name: 'test.md',
      folder: null,
      text,
      saved: true,
      frame: { parts: [], headings: [], diagnostics: [], meta: [], state: { version: 1, lineEnd: '\n' } },
    } as unknown as MarkdownOpened);
    for (const word of ['metadata', 'const', 'link', 'route', 'literal']) {
      const start = text.indexOf(word);
      desk.selection.value = { start, end: start + word.length };
      const selection = markdownSelection(desk);
      if (typeof selection === 'string') throw new Error(selection);
      expect(selection.canReplace?.('changed')).toBe(false);
      expect(selection.replace('changed')).toBe(false);
    }
    expect(desk.lines.all()).toBe(text);
    desk.close();
  });
  it('uses the existing Markdown undo history, preserves CRLF and rejects revision drift', async () => {
    const text = 'Before\r\n' + request + '\r\nNoor\r\nAfter';
    const desk = new Desk({
      session: 's',
      name: 'test.md',
      folder: null,
      text,
      saved: true,
      frame: { parts: [], headings: [], diagnostics: [], meta: [], state: { version: 1, lineEnd: '\r\n' } },
    } as unknown as MarkdownOpened);
    desk.selection.value = { start: text.indexOf(request), end: text.indexOf('After') - 2 };
    const edit = markdownSelection(desk);
    if (typeof edit === 'string') throw new Error(edit);
    expect(edit.replace('<a>')).toBe(false);
    expect(edit.replace(suggestion + '\nNoor')).toBe(true);
    expect(desk.lines.all()).toBe(text.replace(request, suggestion));
    await desk.undo();
    expect(desk.lines.all()).toBe(text);
    expect(edit.replace('stale')).toBe(false);
    const fresh = markdownSelection(desk);
    if (typeof fresh === 'string') throw new Error(fresh);
    desk.edit(put(0, 1, 'X'));
    expect(fresh.replace('stale')).toBe(false);
    desk.close();
  });

  it('uses unified Rephrase/Shorten action labels and preserves a valid selection across window blur', async () => {
    const { view, desk, press } = await review();
    const labels = view.findAll('select option').map((o) => o.text());
    expect(labels).toEqual(['Rephrase', 'Shorten']);

    window.dispatchEvent(new Event('blur'));
    window.dispatchEvent(new Event('focus'));
    await nextTick();
    expect(view.find('[role=alert]').exists()).toBe(false);

    await press('Generate');
    await vi.advanceTimersByTimeAsync(1);
    expect(view.find('[aria-label=Suggestion]').exists()).toBe(true);
    await press('Replace');
    expect(desk.lines.all()).toBe(original.replace(request, suggestion));
    desk.close();
  });

  it('renders an explicit Offline Rules engine badge and word-level diff in RewriteDialog', async () => {
    const { wordDiff } = await import('@/lib/writing');
    const parts = wordDiff('send report monday', 'Could you please send report Monday?');
    expect(parts.some((p) => p.kind === 'del')).toBe(true);
    expect(parts.some((p) => p.kind === 'ins')).toBe(true);
    expect(wordDiff('same', 'same')).toEqual([]);

    const { view, desk, press } = await review();
    expect(view.text()).toContain('Offline Rules');
    await press('Generate');
    await vi.advanceTimersByTimeAsync(1);
    const diff = view.find('[aria-label="Word-level diff"]');
    expect(diff.exists()).toBe(true);
    expect(diff.findAll('del').length).toBeGreaterThan(0);
    expect(diff.findAll('ins').length).toBeGreaterThan(0);
    desk.close();
  });
});
