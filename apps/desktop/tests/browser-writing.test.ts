// @vitest-environment node
import {
  Window,
  type HTMLElement,
  type HTMLInputElement,
  type HTMLOptionElement,
  type HTMLSelectElement,
  type HTMLTextAreaElement,
} from 'happy-dom';
import { describe, expect, it, onTestFinished } from 'vitest';
import toolbar from '../src-tauri/src/browser/controls.html?raw';
import writing from '../src-tauri/src/browser/writing.html?raw';

const selection = 'can you please check this payment before friday';
const original = 'Keep 🌿 বাংলা.\n' + selection + '\nشكرا María';
const suggestion = 'Could you please check this payment before Friday?';

function setup(writingEnabled = true, local = true) {
  function block(): never {
    throw new Error('The writing controls must never fetch anything.');
  }
  const dom = new Window({
    url: 'qhcontrols://localhost/browser',
    settings: {
      disableJavaScriptFileLoading: true,
      fetch: { interceptor: { beforeAsyncRequest: block, beforeSyncRequest: block } },
    },
  }) as Window & {
    render(snapshot: object, failed: boolean): void;
    rewriteSelection(value: { text: string; editable: boolean; site?: boolean }): void;
    rewriteStale(): void;
    rewriteApplied(): void;
    rewriteResult(value: { text: string; error: string }): void;
    closeWriting(): void;
    checkDraft(
      mode?:
        | 'window'
        | 'all'
        | 'tab'
        | 'reload'
        | 'project'
        | 'projects'
        | 'site'
        | 'sites'
        | 'reload-site'
        | 'download'
        | 'downloads'
        | 'reset-session',
      session?: string,
    ): void;
  };
  onTestFinished(() => dom.close());
  const sent: string[] = [];
  Object.assign(dom, { ipc: { postMessage: (command: string) => sent.push(command) } });
  // Execute just the two checked-in scripts, with neither a native bridge nor a provider.
  dom.document.write(toolbar.replace('<!--WRITING-->', () => writing));
  for (const script of dom.document.querySelectorAll('script')) dom.eval(script.textContent);
  const el = <T extends HTMLElement = HTMLElement>(id: string) => dom.document.querySelector<T>('#' + id)!;
  const click = (id: string) => el(id).click();
  const draft = el<HTMLTextAreaElement>('draft');
  const render = (writing: boolean, ollama: boolean) =>
    dom.render(
      {
        writing,
        ollama,
        active: null,
        resources: false,
        loaded: [],
        unloaded: false,
        protected: false,
        eligible: false,
        nav: {
          current: null,
          serial: 1,
          loading: false,
          message: '',
          review: null,
          external: false,
          back: false,
          forward: false,
        },
      },
      false,
    );
  render(writingEnabled, local);
  expect(sent).toEqual(['ready']);
  const select = () => {
    click('writingButton');
    draft.value = original;
    const start = original.indexOf(selection);
    draft.setSelectionRange(start, start + selection.length);
  };
  const localModel = () => {
    const provider = el<HTMLSelectElement>('provider');
    provider.value = 'local';
    provider.dispatchEvent(new dom.Event('change'));
    return el<HTMLInputElement>('modelName');
  };
  const reply = (text = suggestion, error = '') => dom.rewriteResult({ text, error });
  return { dom, el, click, draft, sent, render, select, localModel, reply };
}

describe('Browser Writing Assistant', () => {
  it('asks before discarding a draft even when the writing box is hidden', async () => {
    const { dom, select, click, draft, sent, el } = setup();
    select();
    click('hideDraft');
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    click('keepDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(sent.at(-1)).toBe('keep-draft');
    expect(draft.value).toBe(original);
    dom.checkDraft();
    click('discardDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(el('closeDraft').hasAttribute('open')).toBe(false);
    expect(sent).toEqual(['ready', 'keep-draft', 'discard-draft']);
  });

  it('only skips an empty draft check when no practice replies need protection', () => {
    const { dom, sent, el } = setup();
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(false);
    expect(sent).toEqual(['ready', 'discard-draft']);
  });

  it('explains the scope of a session reset and defaults to keeping the tab', async () => {
    const { dom, sent, el, click, draft } = setup();
    draft.value = original;
    dom.checkDraft('reset-session', 'Session 4 · <b>work</b>');
    expect(el('closeDraftTitle').textContent).toContain('Reset');
    expect(el('closeDraftMessage').textContent).toContain('Session 4 · <b>work</b>');
    expect(el('closeDraftMessage').querySelector('b')).toBeNull();
    expect(el('closeDraftMessage').textContent).toMatch(/cookies.*unsaved/i);
    expect(el('discardDraft').textContent).toBe('Reset session');
    click('keepDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(sent).toEqual(['ready', 'keep-draft']);
    dom.checkDraft('reset-session', 'Session 4');
    click('discardDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(sent).toEqual(['ready', 'keep-draft', 'discard-draft']);
    expect(draft.value).toBe(original);
  });

  it.each(['download', 'downloads'] as const)(
    'protects unfinished files on %s and accepts one explicit decision',
    async (mode) => {
      const { dom, sent, el, click, draft } = setup();
      dom.checkDraft(mode);
      expect(el('closeDraft').hasAttribute('open')).toBe(true);
      expect(el('closeDraftTitle').textContent).toContain(mode === 'download' ? 'close the tab' : 'close Browser');
      expect(el('closeDraftMessage').textContent).toContain('Unfinished files');
      expect(el('keepDraft').textContent).toBe('Keep open');
      expect(el('discardDraft').textContent).toBe('Stop and close');
      expect(sent).toEqual(['ready']);
      click('discardDraft');
      await dom.happyDOM.waitUntilComplete();
      expect(sent).toEqual(['ready', 'discard-draft']);
      draft.value = original;
      dom.checkDraft(mode);
      dom.checkDraft('window');
      expect(el('closeDraftTitle').textContent).toContain('download');
      click('keepDraft');
      await dom.happyDOM.waitUntilComplete();
      expect(sent).toEqual(['ready', 'discard-draft', 'keep-draft']);
      expect(draft.value).toBe(original);
      expect(el('closeDraft').hasAttribute('open')).toBe(false);
    },
  );

  it.each(['project', 'projects'] as const)('warns about ending temporary sessions on %s', async (mode) => {
    const { dom, sent, el, click } = setup();
    dom.checkDraft(mode);
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    expect(el('closeDraftTitle').textContent).toContain('project session');
    expect(el('closeDraftMessage').textContent).toContain('unsaved');
    click('keepDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(sent).toEqual(['ready', 'keep-draft']);
  });

  it.each(['all', 'tab', 'reload'] as const)(
    'protects edited practice replies on %s and accepts one decision per prompt',
    async (mode) => {
      const { dom, sent, el, click, draft } = setup();
      dom.checkDraft(mode);
      expect(el('closeDraft').hasAttribute('open')).toBe(true);
      expect(el('closeDraft').textContent).toContain('changes');
      expect(el('discardDraft').textContent).toBe(mode === 'reload' ? 'Discard and reload' : 'Discard and close');
      expect(sent).toEqual(['ready']);
      click('discardDraft');
      await dom.happyDOM.waitUntilComplete();
      expect(el('closeDraft').hasAttribute('open')).toBe(false);
      expect(sent).toEqual(['ready', 'discard-draft']);
      draft.value = original;
      dom.checkDraft(mode);
      expect(el('closeDraft').hasAttribute('open')).toBe(true);
      expect(el('closeDraft').textContent?.includes('Browser draft')).toBe(mode === 'all');
      click('keepDraft');
      await dom.happyDOM.waitUntilComplete();
      expect(sent).toEqual(['ready', 'discard-draft', 'keep-draft']);
      expect(draft.value).toBe(original);
    },
  );

  it('guides setup while disabled and hides unavailable providers', () => {
    const { dom, el, click, render, sent } = setup(false, false);
    click('writingButton');
    expect(el('enableWriting').hidden).toBe(false);
    expect(el('draftPanel').hidden).toBe(true);
    dom.rewriteSelection({ text: selection, editable: true });
    expect(el('rewritePopup').hasAttribute('open')).toBe(false);
    render(true, false);
    expect(el('localOption').hidden).toBe(true);
    expect(sent).toEqual(['ready']);
  });

  it('reviews only the selected sentence, inserts literal text and undoes exactly one edit', () => {
    const { dom, el, click, draft, sent, select, reply } = setup();
    select();
    draft.dispatchEvent(new dom.MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
    click('phrase');
    expect(el<HTMLTextAreaElement>('originalText').value).toBe(selection);
    expect(sent).toEqual(['ready']);
    click('generate');
    expect(sent).toEqual(['ready', 'rewrite:' + JSON.stringify({ text: selection, action: 'rewrite', model: '' })]);
    const text = '<b>' + suggestion + '</b>';
    reply(text);
    expect(draft.value).toBe(original);
    click('replaceText');
    expect(draft.value).toBe(original.replace(selection, text));
    draft.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'z', ctrlKey: true, bubbles: true, cancelable: true }));
    expect(draft.value).toBe(original);
  });

  it('requires an installed model name, discloses loopback and never retries or switches providers on failure', () => {
    const { select, click, draft, sent, localModel, reply, el } = setup();
    select();
    click('reviewDraft');
    const model = localModel();
    expect(el('localWarning').hidden).toBe(false);
    expect(el('localWarning').textContent).toContain('127.0.0.1:11434');
    for (const name of ['', 'a'.repeat(129), 'url/model', 'cloud:1', 'model:one:two']) {
      model.value = name;
      click('generate');
      expect(sent).toEqual(['ready']);
    }
    model.value = 'example:1b';
    click('generate');
    reply('', 'Local model unavailable.');
    expect(sent).toEqual(['ready', 'rewrite:' + JSON.stringify({ text: selection, action: 'rewrite', model: 'example:1b' })]);
    expect(el('writerNotice').textContent).toContain('Local model unavailable.');
    expect(draft.value).toBe(original);
  });

  it.each(['cancel', 'navigate', 'disable', 'edit', 'selection'])('cannot replace a stale selection after %s', (why) => {
    const { dom, select, click, draft, el, reply, render } = setup();
    select();
    click('reviewDraft');
    click('generate');
    if (why === 'cancel') click('cancelRewrite');
    if (why === 'navigate') dom.closeWriting();
    if (why === 'disable') render(false, false);
    // Even an edit followed by Undo must invalidate the original revision.
    if (why === 'edit') draft.dispatchEvent(new dom.Event('input'));
    if (why === 'selection') draft.setSelectionRange(0, 4);
    reply();
    expect(el('replaceText').hidden).toBe(true);
    click('replaceText');
    expect(draft.value).toBe(original);
  });

  it('allows Copy on a read-only sample and sends a replacement only for an explicitly accepted edit', () => {
    const { dom, click, el, reply, sent } = setup();
    dom.rewriteSelection({ text: selection, editable: false });
    click('generate');
    reply();
    expect(el('copySuggestion').hidden).toBe(false);
    expect(el('replaceText').hidden).toBe(true);
    click('cancelRewrite');
    expect(sent.at(-1)).toBe('dismiss');
    dom.rewriteSelection({ text: selection, editable: true });
    click('generate');
    reply();
    expect(sent.some((message) => message.startsWith('replace:'))).toBe(false);
    click('replaceText');
    expect(sent.at(-1)).toBe('replace:' + suggestion);
  });

  it.each(['site', 'sites', 'reload-site'] as const)('protects interactive sessions on %s', async (mode) => {
    const { dom, el, click, sent } = setup();
    dom.checkDraft(mode);
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    expect(el('closeDraft').textContent).toContain('unsaved');
    expect(el('closeDraft').textContent).not.toMatch(/practice|project/);
    click('keepDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(sent).toEqual(['ready', 'keep-draft']);
  });

  it.each(['grammar', 'shorten', 'friendly', 'professional', 'expand', 'translate', 'custom'])(
    'sends only an explicit %s instruction and allows a reviewed retry',
    (action) => {
      const { dom, draft, el, sent, click, reply, localModel, select } = setup();
      select();
      click('reviewDraft');
      expect(el('provider').textContent).not.toMatch(/demo/i);
      localModel().value = 'local-model:3b';
      const selector = el<HTMLSelectElement>('rewriteAction');
      selector.value = action;
      selector.dispatchEvent(new dom.Event('change'));
      const extra: Record<string, string> = {};
      if (action === 'translate' || action === 'custom') {
        click('generate');
        expect(sent).toEqual(['ready']);
        if (action === 'translate') {
          extra.language = 'বাংলা';
          el<HTMLInputElement>('targetLanguage').value = extra.language;
        } else {
          extra.instruction = 'Keep the tone warm.';
          el<HTMLTextAreaElement>('customInstruction').value = extra.instruction;
        }
      }
      expect(sent).toEqual(['ready']);
      click('generate');
      click('generate');
      const message = 'rewrite:' + JSON.stringify({ text: selection, action, model: 'local-model:3b', ...extra });
      expect(sent).toEqual(['ready', message]);
      reply();
      expect(el('generate').textContent).toBe('Regenerate');
      click('generate');
      expect(sent).toEqual(['ready', message, message]);
      reply('Keep 10 EUR by Friday');
      expect(el('writerNotice').textContent).toContain('numbers');
      expect(el('changedDetails').hidden).toBe(false);
      expect(el('oldDetails').textContent).toContain('friday');
      expect(el('newDetails').textContent).toContain('10');
      expect(el('copySuggestion').hidden).toBe(false);
      expect(draft.value).toBe(original);
      click('cancelRewrite');
      expect(el<HTMLTextAreaElement>('customInstruction').value).toBe('');
      expect(el<HTMLInputElement>('targetLanguage').value).toBe('');
    },
  );

  it('requires an explicit provider and keeps private custom instructions local', () => {
    const { dom, el, sent, select, click, localModel } = setup();
    select();
    click('reviewDraft');
    const custom = el<HTMLSelectElement>('rewriteAction').querySelector<HTMLOptionElement>('option[value="custom"]')!;
    expect(custom.disabled).toBe(true);
    localModel().value = 'local-model';
    expect(custom.disabled).toBe(false);
    const selector = el<HTMLSelectElement>('rewriteAction');
    selector.value = 'custom';
    selector.dispatchEvent(new dom.Event('change'));
    el<HTMLTextAreaElement>('customInstruction').value = 'Use password: example';
    click('generate');
    expect(sent).toEqual(['ready']);
    expect(el('writerNotice').textContent).toMatch(/private/);
  });

  it('keeps a website suggestion for copying if replacement is stale', () => {
    const { dom, click, el, reply, sent } = setup();
    dom.rewriteSelection({ text: selection, editable: true, site: true });
    click('generate');
    reply();
    click('replaceText');
    expect(el('rewritePopup').hasAttribute('open')).toBe(true);
    expect(sent.at(-1)).toBe('replace:' + suggestion);
    dom.rewriteStale();
    expect(el('replaceText').hidden).toBe(true);
    expect(el('copySuggestion').hidden).toBe(false);
    expect(el<HTMLTextAreaElement>('suggestion').value).toBe(suggestion);
    const before = sent.length;
    click('replaceText');
    click('generate');
    expect(sent.length).toBe(before);
    click('cancelRewrite');
    expect(sent.at(-1)).toBe('dismiss');
    dom.rewriteSelection({ text: selection, editable: true, site: true });
    click('generate');
    reply();
    click('replaceText');
    dom.rewriteApplied();
    expect(el('rewritePopup').hasAttribute('open')).toBe(false);
    expect(el<HTMLTextAreaElement>('suggestion').value).toBe('');
  });

  it('preserves native right-click on Shift+right-click or empty selection and provides ARIA menu keyboard navigation', () => {
    const { dom, el, select } = setup();
    const draft = el<HTMLTextAreaElement>('draft');
    const menu = el('draftMenu');

    // Empty selection preserves native right-click
    draft.value = 'Hello world';
    draft.setSelectionRange(0, 0);
    const emptyCtx = new dom.MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    draft.dispatchEvent(emptyCtx);
    expect(emptyCtx.defaultPrevented).toBe(false);
    expect(menu.hasAttribute('open')).toBe(false);

    // Shift+right-click with selection preserves native menu
    select();
    const shiftCtx = new dom.MouseEvent('contextmenu', { bubbles: true, cancelable: true, shiftKey: true });
    draft.dispatchEvent(shiftCtx);
    expect(shiftCtx.defaultPrevented).toBe(false);
    expect(menu.hasAttribute('open')).toBe(false);

    // Normal right-click opens ARIA menu with keyboard navigation
    const normalCtx = new dom.MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    draft.dispatchEvent(normalCtx);
    expect(normalCtx.defaultPrevented).toBe(true);
    expect(menu.hasAttribute('open')).toBe(true);
    expect(menu.getAttribute('role')).toBe('menu');
    const items = Array.from(menu.querySelectorAll<HTMLElement>('[role="menuitem"]'));
    expect(items).toHaveLength(3);
    const [phrase, shorten, copyItem] = items as [HTMLElement, HTMLElement, HTMLElement];
    expect(dom.document.activeElement).toBe(phrase);

    menu.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }));
    expect(dom.document.activeElement).toBe(shorten);
    menu.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'End', bubbles: true, cancelable: true }));
    expect(dom.document.activeElement).toBe(copyItem);
    menu.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Home', bubbles: true, cancelable: true }));
    expect(dom.document.activeElement).toBe(phrase);
    menu.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true, cancelable: true }));
    expect(dom.document.activeElement).toBe(copyItem);
    menu.dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    expect(menu.hasAttribute('open')).toBe(false);
    expect(dom.document.activeElement).toBe(draft);
  });

  it('supports Send to Markdown Studio, engine badge, word-level diff, and one-click Offline Rules fallback', () => {
    const { dom, el, click, draft, sent } = setup(true, true);
    click('writingButton');
    draft.value = 'can you please send the report on monday';
    draft.dispatchEvent(new dom.Event('input'));

    click('sendDraftStudio');
    expect(sent.at(-1)).toBe('send-draft-studio:can you please send the report on monday');

    // Open rewrite dialog on selected draft text
    draft.setSelectionRange(0, draft.value.length);
    click('reviewDraft');
    expect(el('engineBadge').textContent).toBe('Offline Rules');

    // Switch to Local Ollama, simulate error, and verify one-click fallback to Offline Rules
    const provider = el<HTMLSelectElement>('provider');
    provider.value = 'local';
    provider.dispatchEvent(new dom.Event('change'));
    el<HTMLInputElement>('modelName').value = 'llama3.2';
    el('modelName').dispatchEvent(new dom.Event('input'));
    expect(el('engineBadge').textContent).toBe('Local Ollama · llama3.2');

    click('generate');
    dom.rewriteResult({ text: '', error: 'Local Ollama is not running.' });
    expect(el('fallbackRules').hidden).toBe(false);

    click('fallbackRules');
    expect(provider.value).toBe('basic');
    expect(el('engineBadge').textContent).toBe('Offline Rules');
    expect(el('fallbackRules').hidden).toBe(true);

    // Deliver Offline Rules suggestion and verify accessible word-level diff (<del>/<ins>)
    dom.rewriteResult({ text: 'Could you please send the report on Monday?', error: '' });
    expect(el('wordDiff').hidden).toBe(false);
    expect(el('wordDiff').querySelectorAll('del').length).toBeGreaterThan(0);
    expect(el('wordDiff').querySelectorAll('ins').length).toBeGreaterThan(0);
  });
});
