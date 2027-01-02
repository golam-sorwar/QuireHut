// @vitest-environment node
import {
  Window,
  type HTMLButtonElement,
  type HTMLElement,
  type HTMLInputElement,
  type HTMLOptionElement,
  type HTMLSelectElement,
  type HTMLTextAreaElement,
} from 'happy-dom';
import { describe, expect, it, onTestFinished, vi } from 'vitest';
import toolbar from './browser-toolbar';
import writing from '../src-tauri/src/browser/writing.html?raw';

const selection = 'can you please check this payment before friday';
const original = 'Keep 🌿 বাংলা.\n' + selection + '\nشكرا María';
const suggestion = 'Could you please check this payment before Friday?';
const transferId = '0123456789abcdef0123456789abcdef';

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
    draftRecovery(enabled: boolean, saved: { revision: number; text: string; transferId: string } | null, notice: string): void;
    draftCheckpoint(attemptedVersion: number, savedRevision: number, deferred?: boolean): void;
    draftReceipt(revision: number, durable: boolean, message: string, opened: boolean, closed?: boolean): void;
    cancelDraftClose(prompt: string): void;
    ownerDisconnected(): void;
    checkDraft(
      mode?:
        | 'window'
        | 'all'
        | 'tab'
        | 'reload'
        | 'project'
        | 'projects'
        | 'sites'
        | 'reload-site'
        | 'download'
        | 'downloads'
        | 'studio'
        | 'sleep'
        | 'keep-group'
        | 'close-group'
        | 'reset-session',
      session?: string,
      prompt?: string,
      watch?: boolean,
      unfinishedPage?: boolean,
    ): void;
  };
  onTestFinished(() => dom.close());
  const sent: string[] = [];
  Object.assign(dom, { ipc: { postMessage: (command: string) => sent.push(command) } });
  // Execute just the two checked-in scripts, with neither a native bridge nor a provider.
  dom.document.write(toolbar.replace('<!--WRITING-->', () => writing));
  for (const script of dom.document.querySelectorAll('script')) dom.eval(script.textContent);
  // The helper numbers each prompt, including local tab closes.
  const check = dom.checkDraft;
  let serial = 0;
  dom.checkDraft = (mode, session, prompt = String(++serial), watch = false, unfinishedPage = false) =>
    check(mode, session, prompt, watch, unfinishedPage);
  const el = <T extends HTMLElement = HTMLElement>(id: string) => dom.document.querySelector<T>('#' + id)!;
  const click = (id: string) => el(id).click();
  const draft = el<HTMLTextAreaElement>('draft');
  const edit = (text: string) => {
    draft.value = text;
    draft.dispatchEvent(new dom.Event('input'));
  };
  const copied: string[] = [];
  Object.assign(dom.document, {
    execCommand(command: string) {
      const field = dom.document.activeElement;
      if (command !== 'copy' || !(field instanceof dom.HTMLTextAreaElement)) return false;
      copied.push(field.value.slice(field.selectionStart, field.selectionEnd));
      return true;
    },
  });
  const render = (writing: boolean, ollama: boolean, overrides: object = {}) =>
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
        ...overrides,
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
  return { dom, el, click, draft, edit, sent, copied, render, select, localModel, reply };
}

function timedPad() {
  const pad = setup();
  // The toolbar runs in its own window, outside Vitest's global clock.
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval'] });
  Object.assign(pad.dom, { setTimeout, clearTimeout, setInterval, clearInterval });
  onTestFinished(() => {
    vi.useRealTimers();
  });
  return pad;
}

describe('Browser Writing Assistant', () => {
  it('restores once, saves exact edits on pause and leaves time to persist within five seconds of continuous typing', () => {
    const { dom, draft, edit, sent } = timedPad();
    dom.draftRecovery(true, { revision: 8, text: original, transferId }, 'Recovered your draft.');
    expect(draft.value).toBe(original);
    const matched = `match-draft:8:${transferId}`;
    vi.advanceTimersByTime(5000);
    expect(sent).toEqual(['ready', matched]);
    const text = '  🌱:বাংলা\n\t ';
    edit('first');
    vi.advanceTimersByTime(250);
    edit(text);
    expect(sent).toEqual(['ready', matched]);
    vi.advanceTimersByTime(1000);
    expect(sent).toEqual(['ready', matched, `save-draft:10:${text}`]);
    for (let i = 1; i <= 40; i++) {
      edit(String(i));
      vi.advanceTimersByTime(250);
    }
    vi.advanceTimersByTime(5000);
    expect(sent.slice(3)).toEqual(['save-draft:26:16', 'save-draft:42:32', 'save-draft:50:40']);
    edit('');
    vi.advanceTimersByTime(1000);
    expect(sent.at(-1)).toBe('save-draft:51:');
  });

  it('checkpoints accepted replacements and undo but not suggestions', () => {
    const { dom, select, click, reply, sent } = timedPad();
    dom.draftRecovery(true, null, '');
    select();
    click('reviewDraft');
    click('generate');
    reply();
    vi.advanceTimersByTime(5000);
    expect(sent).toHaveLength(2);
    click('replaceText');
    vi.advanceTimersByTime(1000);
    click('undoDraft');
    vi.advanceTimersByTime(1000);
    expect(sent.slice(2)).toEqual([`save-draft:1:${original.replace(selection, suggestion)}`, `save-draft:2:${original}`]);
  });

  it.each(['new words', ''])('protects both copies when a late restore finds a touched draft: %j', (text) => {
    const { dom, draft, edit, sent, click, el } = timedPad();
    edit('typing');
    edit(text);
    dom.draftRecovery(true, { revision: 12, text: original, transferId }, '');
    expect(draft.value).toBe(text);
    expect(el('replaceSavedDraft').hidden).toBe(false);
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    expect(el('closeRecoveryNotice').textContent).toContain('paused');
    dom.cancelDraftClose('1');
    edit('later');
    vi.advanceTimersByTime(6000);
    dom.checkDraft();
    expect(sent).toEqual(['ready']);
    click('keepDraft');
    click('replaceSavedDraft');
    expect(sent.slice(1)).toEqual(['keep-draft:2', `match-draft:12:${transferId}`, 'save-draft:14:later']);
    expect(draft.value).toBe('later');
  });

  it('shows recovery failure, retries the current draft and never erases newer edits on a late receipt', () => {
    const { dom, click, draft, edit, el, sent } = timedPad();
    dom.draftRecovery(true, null, '');
    edit(original);
    vi.advanceTimersByTime(1000);
    dom.draftRecovery(true, null, 'Could not save <b>draft</b>.');
    expect(el('recoveryNotice').textContent).toContain('Could not save <b>draft</b>.');
    expect(el('recoveryNotice').querySelector('b')).toBeNull();
    expect(el('retryDraft').hidden).toBe(false);
    click('retryDraft');
    expect(sent).toEqual(['ready', `save-draft:1:${original}`, `save-draft:1:${original}`]);
    click('sendDraftStudio');
    edit('new words');
    dom.draftReceipt(1, true, 'Sent to Markdown Studio.', true);
    expect(sent.at(-1)).toBe(`send-draft-studio:1:${original}`);
    expect(el('draftNotice').textContent).toContain('Sent to Markdown Studio.');
    expect(draft.value).toBe('new words');
    vi.advanceTimersByTime(1000);
    expect(sent.at(-1)).toBe('save-draft:2:new words');
    expect(sent.some((message) => message.startsWith('ack-draft:'))).toBe(false);
  });

  it('flushes the same revision before sending and acknowledges only a durable current receipt', () => {
    const { dom, click, draft, edit, el, sent, copied } = timedPad();
    dom.draftRecovery(true, { revision: 9, text: original, transferId }, '');
    const text = '  :\n' + original + '\t ';
    edit(text);
    click('sendDraftStudio');
    expect(sent).toEqual(['ready', `match-draft:9:${transferId}`, `save-draft:10:${text}`, `send-draft-studio:10:${text}`]);
    dom.draftReceipt(10, false, 'Studio could not keep this draft.', false);
    expect(sent).toHaveLength(4);
    click('sendDraftStudio');
    dom.draftReceipt(10, true, 'Sent to Markdown Studio.', true);
    vi.advanceTimersByTime(6000);
    expect(sent.slice(4)).toEqual([`send-draft-studio:10:${text}`, 'ack-draft:10']);
    expect(el('draftNotice').textContent).toBe('Sent to Markdown Studio.');
    expect(draft.value).toBe(text);
    expect(copied).toEqual([]);
  });

  it.each([false, true])(
    'shows only the opened revision, then retries the same text on a temporary failure (durable: %s)',
    (durable) => {
      const { dom, click, edit, el, sent, draft } = timedPad();
      dom.draftRecovery(true, null, '');
      edit(original);
      click('sendDraftStudio');
      click('sendDraftStudio');
      expect(sent).toEqual(['ready', `save-draft:1:${original}`, `send-draft-studio:1:${original}`]);
      dom.draftCheckpoint(1, 1);
      dom.draftReceipt(1, durable, 'Opened in Markdown Studio.', true);
      vi.advanceTimersByTime(31000);
      expect(el('sendDraftStudio').textContent).toBe('Show in Studio');
      expect(sent.includes('ack-draft:1')).toBe(durable);
      click('sendDraftStudio');
      click('sendDraftStudio');
      expect(sent.filter((message) => message.startsWith('show-draft:'))).toEqual(['show-draft:1']);
      dom.draftReceipt(1, false, 'Studio did not respond.', false);
      expect(el('sendDraftStudio').textContent).toBe('Retry');
      expect(el('draftNotice').textContent).toBe('Studio did not respond.');
      click('sendDraftStudio');
      expect(sent.slice(-2)).toEqual(['show-draft:1', `send-draft-studio:1:${original}`]);
      expect(draft.value).toBe(original);
    },
  );

  it('keeps the draft but stops offering a closed Studio document until the next edit', () => {
    const { dom, click, edit, el, sent, draft } = timedPad();
    dom.draftRecovery(true, { revision: 1, text: original, transferId }, '');
    click('sendDraftStudio');
    dom.draftReceipt(1, true, 'Opened.', true);
    dom.draftCheckpoint(1, 0);
    expect(el('recoveryNotice').textContent).toContain('removed its recovery copy');
    dom.checkDraft();
    dom.draftReceipt(1, false, 'Document closed. Copy your draft or edit it to send again.', false, true);
    expect(el('closeStudioNotice').textContent).toContain('Copy your draft');
    expect(el('sendDraftOnClose').hidden).toBe(true);
    expect(el('sendDraftStudio').hidden).toBe(true);
    click('sendDraftOnClose');
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    click('keepDraft');
    dom.checkDraft();
    expect(el('closeStudioNotice').textContent).toContain('Copy your draft');
    click('keepDraft');
    click('sendDraftStudio');
    expect(draft.value).toBe(original);
    expect(sent.filter((s) => s.startsWith('show-draft:'))).toEqual([]);
    expect(sent.filter((s) => s.startsWith('send-draft-studio:'))).toHaveLength(1);
    edit(original + '!');
    expect(el('sendDraftStudio').hidden).toBe(false);
    click('sendDraftStudio');
    expect(sent.at(-1)).toBe(`send-draft-studio:2:${original}!`);
  });

  it('offers a manual retry after 30 seconds of silence without sending twice or leaking text', () => {
    const { dom, click, edit, el, sent } = timedPad();
    edit(original);
    click('sendDraftStudio');
    vi.advanceTimersByTime(29999);
    expect(el('sendDraftStudio').textContent).not.toBe('Retry');
    dom.checkDraft();
    click('sendDraftOnClose');
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    vi.advanceTimersByTime(1);
    expect(el('sendDraftStudio').textContent).toBe('Retry');
    expect(el('sendDraftOnClose').textContent).toBe('Retry');
    expect(el('draftNotice').textContent).not.toContain(selection);
    expect(sent).toEqual(['ready', `send-draft-studio:1:${original}`]);
    click('sendDraftOnClose');
    expect(sent.slice(2)).toEqual(['keep-draft:1', `send-draft-studio:1:${original}`]);
    dom.draftReceipt(1, false, 'Opened.', true);
    dom.checkDraft();
    expect(el('sendDraftOnClose').textContent).toBe('Show in Studio');
    click('sendDraftOnClose');
    expect(sent.slice(-2)).toEqual(['keep-draft:2', 'show-draft:1']);
  });

  it('restores Send on editing and ignores an older receipt while waiting for the new revision', () => {
    const { dom, click, edit, el, sent } = timedPad();
    edit('first');
    click('sendDraftStudio');
    dom.draftReceipt(1, false, 'Opened.', true);
    edit('second');
    expect(el('sendDraftStudio').textContent).toBe('Send to Markdown Studio');
    click('sendDraftStudio');
    dom.draftReceipt(1, true, 'Old receipt.', true);
    expect(el('draftNotice').textContent).not.toContain('Old receipt.');
    vi.advanceTimersByTime(30000);
    expect(el('sendDraftStudio').textContent).toBe('Retry');
    edit('third');
    vi.advanceTimersByTime(30000);
    expect(el('sendDraftStudio').textContent).toBe('Send to Markdown Studio');
    expect(sent).toEqual(['ready', 'send-draft-studio:1:first', 'send-draft-studio:2:second']);
  });

  it('revokes the old receipt on a recovery change and retries without a checkpoint while recovery is off', () => {
    const { dom, click, edit, el, sent } = timedPad();
    dom.draftRecovery(true, null, '');
    edit(original);
    click('sendDraftStudio');
    dom.draftCheckpoint(1, 1);
    dom.draftReceipt(1, false, 'Opened.', true);
    dom.draftRecovery(false, null, '');
    dom.draftReceipt(1, true, 'Old receipt.', true);
    expect(el('sendDraftStudio').textContent).toBe('Retry');
    click('sendDraftStudio');
    dom.draftReceipt(1, false, 'Opened.', true);
    click('sendDraftStudio');
    expect(sent.slice(3)).toEqual([`send-draft-studio:1:${original}`, 'show-draft:1']);
    dom.draftRecovery(true, null, '');
    dom.draftReceipt(1, false, 'Studio document closed.', false, true);
    expect(el('sendDraftStudio').hidden).toBe(true);
    edit('New revision');
    dom.draftReceipt(1, false, 'Studio document closed.', false, true);
    expect(el('sendDraftStudio').hidden).toBe(false);
    expect(el('draftNotice').textContent).toBe('');
  });

  it('stops waiting on disconnection instead of inviting a retry', () => {
    const { dom, click, draft, edit, el, sent } = timedPad();
    click('writingButton');
    edit('first');
    el('sendDraftStudio').focus();
    click('sendDraftStudio');
    dom.ownerDisconnected();
    expect(dom.document.activeElement === draft).toBe(true);
    vi.advanceTimersByTime(30000);
    dom.draftReceipt(1, false, 'Too late.', false);
    expect(el('studioStatus').textContent).toMatch(/lost contact/i);
    expect(el('draftNotice').textContent).toBe('');
    expect(sent).toEqual(['ready', 'send-draft-studio:1:first']);
  });

  it('keeps an article refusal visible when an earlier draft receipt arrives', () => {
    const { dom, click, edit, el, render } = timedPad();
    edit(original);
    click('sendDraftStudio');
    render(true, true, {
      active: 'Web',
      readers: [{ id: '7', current: true, loaded: true }],
      studioSource: '7:3',
      studioState: 'retry',
    });
    expect(el('studioStatus').textContent).toContain('Retry');
    dom.draftReceipt(1, true, 'Opened.', true);
    expect(el('studioStatus').textContent).toContain('Retry');
    expect(el('sendDraftStudio').textContent).toBe('Show in Studio');
  });

  it('keeps transfer actions and delayed notices out of Private tabs and disconnected windows', () => {
    const { dom, click, edit, el, render, sent } = timedPad();
    edit(original);
    click('sendDraftStudio');
    render(true, true, { readers: [{ id: '7', current: true, private: true, blank: true }] });
    dom.draftReceipt(1, true, 'Opened.', true);
    vi.advanceTimersByTime(30000);
    click('sendDraftStudio');
    expect(el('studioStatus').hidden).toBe(true);
    expect(el('sendDraftStudio').hidden).toBe(true);
    render(true, true);
    expect(el('sendDraftStudio').textContent).toBe('Show in Studio');
    dom.ownerDisconnected();
    dom.draftReceipt(1, false, 'Late refusal.', false);
    vi.advanceTimersByTime(30000);
    click('sendDraftStudio');
    expect(el('studioStatus').textContent).toMatch(/lost contact/i);
    expect(el('sendDraftStudio').hidden).toBe(true);
    expect(sent).toEqual(['ready', `send-draft-studio:1:${original}`]);
  });

  it('never restores or implicitly discards an existing copy with recovery off', () => {
    const { dom, sent, draft, el } = setup();
    dom.draftRecovery(false, { revision: 2, text: original, transferId }, '');
    expect(draft.value).toBe('');
    expect(el('recoveryNotice').textContent).toMatch(/off.*unchanged/i);
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    expect(sent).toEqual(['ready']);
  });

  it('cancels pending edits when recovery goes off and sends without checkpointing', () => {
    const { dom, edit, sent, click } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('one');
    dom.draftRecovery(false, null, '');
    vi.advanceTimersByTime(5000);
    edit('   ');
    vi.advanceTimersByTime(5000);
    dom.checkDraft();
    click('sendDraftOnClose');
    expect(sent).toEqual(['ready', 'keep-draft:1', 'send-draft-studio:2:   ']);
  });

  it('keeps a recovery record out of a Private tab even if it arrives late', () => {
    const { dom, draft, render, sent } = timedPad();
    render(true, true, { readers: [{ id: '7', current: true, private: true, blank: true }] });
    dom.draftRecovery(true, { revision: 9, text: original, transferId }, '');
    expect(draft.value).toBe('');
    vi.advanceTimersByTime(6000);
    expect(sent).toEqual(['ready']);
    render(false, false);
    expect(draft.value).toBe('');
    render(true, true);
    expect(draft.value).toBe(original);
    expect(sent).toEqual(['ready', `match-draft:9:${transferId}`]);
  });

  it('drops a deferred restore if recovery is turned off while Writing is disabled', () => {
    const { dom, draft, render, click, sent, el } = setup(false, false);
    dom.draftRecovery(true, { revision: 9, text: original, transferId }, '');
    click('writingButton');
    expect(el('draftPanel').hidden).toBe(true);
    expect(draft.value).toBe('');
    dom.draftRecovery(false, null, '');
    render(true, true);
    expect(draft.value).toBe('');
    expect(sent).toEqual(['ready']);
  });

  it('names the flushed revision only on a deliberate window discard, never on a tab close', () => {
    const { dom, edit, click, sent } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('A');
    dom.checkDraft('tab');
    click('discardDraft');
    edit('B');
    dom.checkDraft();
    click('discardDraft');
    expect(sent).toEqual(['ready', 'save-draft:1:A', 'discard-draft:1:0', 'save-draft:2:B', 'discard-draft:2:2']);
  });

  it('requires explicit consent to discard a cleared recovery copy and keeps the restored words out of the prompt', () => {
    const { dom, edit, click, el, sent } = timedPad();
    dom.draftRecovery(true, { revision: 8, text: original, transferId }, '');
    edit('');
    dom.checkDraft();
    expect(sent.at(-1)).toBe('save-draft:9:');
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    expect(el('closeDraft').textContent).toContain('recovery copy');
    expect(el('closeDraft').textContent).not.toContain(original);
    expect(el('sendDraftOnClose').hidden).toBe(true);
    click('keepDraft');
    expect(sent.at(-1)).toBe('keep-draft:1');
    dom.draftCheckpoint(9, 8);
    dom.checkDraft('tab');
    click('discardDraft');
    expect(sent.at(-1)).toBe('discard-draft:2:0');
    dom.checkDraft();
    click('discardDraft');
    expect(sent.at(-1)).toBe('discard-draft:3:8');
  });

  it.each([false, true])('uses the actual checkpoint when a later save fails (reply during close: %s)', (late) => {
    const { dom, edit, click, sent, el } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('saved');
    vi.advanceTimersByTime(1000);
    dom.draftCheckpoint(1, 1);
    edit('not saved');
    vi.advanceTimersByTime(1000);
    if (!late) dom.draftCheckpoint(2, 1);
    edit('');
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    if (late) {
      click('discardDraft');
      expect(sent.at(-1)).toBe('save-draft:3:');
      dom.draftCheckpoint(2, 1);
    }
    click('discardDraft');
    expect(sent.at(-1)).toBe('discard-draft:1:1');
  });

  it('keeps an earlier restored copy when a nonempty edit fails to save and is discarded', () => {
    const { dom, draft, edit, click, sent } = timedPad();
    dom.draftRecovery(true, { revision: 8, text: original, transferId }, '');
    edit('new words');
    dom.checkDraft();
    dom.draftCheckpoint(9, 8);
    dom.draftRecovery(true, null, 'Saving failed.');
    expect(draft.value).toBe('new words');
    click('discardDraft');
    expect(sent.at(-1)).toBe('discard-draft:1:0');
  });

  it('does not ask to discard a pristine draft or a cleared draft that never reached disk', () => {
    const { dom, edit, el, sent } = timedPad();
    dom.draftRecovery(true, null, '');
    dom.checkDraft();
    expect(sent.at(-1)).toBe('discard-draft:1:0');
    edit('not saved');
    vi.advanceTimersByTime(1000);
    dom.draftCheckpoint(1, 0);
    edit('');
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(false);
    expect(sent.at(-1)).toBe('discard-draft:2:0');
  });

  it('revokes permission when a different copy appears during the cleared-draft prompt', () => {
    const { dom, edit, click, sent, draft } = timedPad();
    dom.draftRecovery(true, { revision: 8, text: original, transferId }, '');
    edit('');
    dom.checkDraft();
    dom.draftRecovery(true, { revision: 10, text: 'another copy', transferId }, '');
    dom.draftCheckpoint(9, 8);
    expect(draft.value).toBe('');
    click('discardDraft');
    expect(sent.at(-1)).toBe('discard-draft:1:0');
  });

  it('reschedules a dropped write after recovery resumes without replacing a different saved draft', () => {
    const { dom, edit, sent, draft, el } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('current');
    vi.advanceTimersByTime(1000);
    dom.draftRecovery(false, null, '');
    dom.draftCheckpoint(1, 0);
    vi.advanceTimersByTime(5000);
    expect(sent).toEqual(['ready', 'save-draft:1:current']);
    dom.draftRecovery(true, null, '');
    vi.advanceTimersByTime(5000);
    expect(sent.slice(1)).toEqual(['save-draft:1:current', 'save-draft:1:current']);
    dom.draftRecovery(false, null, '');
    dom.draftRecovery(true, { revision: 8, text: original, transferId }, '');
    dom.draftCheckpoint(1, 1);
    vi.advanceTimersByTime(5000);
    expect(draft.value).toBe('current');
    expect(el('replaceSavedDraft').hidden).toBe(false);
    expect(sent).toHaveLength(3);
  });

  it.each([false, true])('protects the draft after a failed recovery opt-out (conflict: %s)', (conflict) => {
    const { dom, edit, click, sent, draft } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('sent');
    click('sendDraftStudio');
    dom.draftCheckpoint(1, 1);
    dom.draftReceipt(1, true, 'Saved.', true);
    dom.draftCheckpoint(1, 0);
    dom.draftRecovery(false, null, '');
    vi.advanceTimersByTime(5000);
    expect(sent).toEqual(['ready', 'save-draft:1:sent', 'send-draft-studio:1:sent', 'ack-draft:1']);
    dom.draftRecovery(true, conflict ? { revision: 8, text: original, transferId } : null, '');
    vi.advanceTimersByTime(5000);
    expect(draft.value).toBe('sent');
    expect(sent.slice(4)).toEqual(conflict ? [] : ['save-draft:1:sent']);
  });

  it.each([false, true])('asks before discarding a copy that survived acknowledgement (late reply: %s)', (late) => {
    const { dom, edit, click, sent, el } = timedPad();
    dom.draftRecovery(true, { revision: 8, text: original, transferId }, '');
    click('sendDraftStudio');
    dom.draftReceipt(8, true, 'Saved.', true);
    expect(sent.at(-1)).toBe('ack-draft:8');
    const failed = () => {
      dom.draftRecovery(true, null, 'The saved draft could not be removed.');
      dom.draftCheckpoint(8, 8);
    };
    if (!late) failed();
    edit('');
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    expect(sent.at(-1)).toBe('save-draft:9:');
    if (late) failed();
    click('discardDraft');
    expect(sent.at(-1)).toBe('discard-draft:1:8');
  });

  it('forgets a removed checkpoint only after the acknowledgement result and ignores a late save reply', () => {
    const { dom, edit, click, sent } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('sent');
    click('sendDraftStudio');
    dom.draftReceipt(1, true, 'Saved.', true);
    dom.draftCheckpoint(1, 1);
    dom.draftCheckpoint(1, 0);
    dom.draftCheckpoint(1, 1);
    vi.advanceTimersByTime(5000);
    expect(sent.at(-1)).toBe('ack-draft:1');
    edit('');
    dom.checkDraft();
    expect(sent.at(-1)).toBe('discard-draft:1:0');
    edit('new');
    vi.advanceTimersByTime(1000);
    expect(sent.at(-1)).toBe('save-draft:3:new');
  });

  it('keeps a restored draft available for copy and deliberate discard after disabling Writing', () => {
    const { dom, draft, render, click, sent, copied, el } = timedPad();
    dom.draftRecovery(true, { revision: 9, text: original, transferId }, '');
    render(false, false);
    click('writingButton');
    expect(el('scratch').hidden).toBe(false);
    expect(el('draftPanel').hidden).toBe(false);
    expect(draft.readOnly).toBe(true);
    expect(el('reviewDraft').hidden).toBe(true);
    expect(el('sendDraftStudio').hidden).toBe(true);
    click('copyDraft');
    expect(copied).toEqual([original]);
    dom.checkDraft();
    expect(el('sendDraftOnClose').hidden).toBe(true);
    click('discardDraft');
    expect(sent).toEqual(['ready', `match-draft:9:${transferId}`, 'discard-draft:1:9']);
  });

  it.each([false, true])('preserves checkpoint A when discarding B after recovery resumes (Private: %s)', (privateTab) => {
    const { dom, edit, render, sent, click, el, draft } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('A');
    vi.advanceTimersByTime(1000);
    dom.draftRecovery(false, null, '');
    edit('B');
    if (privateTab) render(true, true, { readers: [{ id: '1', current: true, private: true, blank: true }] });
    dom.draftRecovery(true, { revision: 1, text: 'A', transferId }, '');
    render(true, true);
    vi.advanceTimersByTime(6000);
    expect(draft.value).toBe('B');
    expect(el('replaceSavedDraft').hidden).toBe(false);
    dom.checkDraft();
    click('discardDraft');
    expect(sent).toEqual(['ready', 'save-draft:1:A', 'discard-draft:1:0']);
  });

  it('never authorizes a different copy found by Retry until Replace is chosen', () => {
    const { dom, edit, sent, click, el } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('typing');
    edit('B');
    vi.advanceTimersByTime(1000);
    dom.draftRecovery(true, null, 'Locked.');
    click('retryDraft');
    dom.draftRecovery(true, { revision: 1, text: 'A', transferId }, '');
    edit('C');
    click('retryDraft');
    vi.advanceTimersByTime(6000);
    expect(sent).toEqual(['ready', 'save-draft:2:B', 'save-draft:2:B']);
    expect(el('recoveryNotice').textContent).toContain('paused');
    click('replaceSavedDraft');
    expect(sent.slice(3)).toEqual([`match-draft:1:${transferId}`, 'save-draft:3:C']);
  });

  it('suspends pending checkpoints and refuses sends in Private, then resumes on a public tab', () => {
    const { dom, edit, render, sent, el, click, draft } = timedPad();
    dom.draftRecovery(true, null, '');
    edit(original);
    render(true, true, { readers: [{ id: '7', current: true, private: true, blank: true }] });
    vi.advanceTimersByTime(6000);
    dom.checkDraft();
    expect(el('sendDraftOnClose').hidden).toBe(true);
    click('sendDraftOnClose');
    click('sendDraftStudio');
    expect(sent).toEqual(['ready']);
    click('keepDraft');
    render(true, true);
    vi.advanceTimersByTime(1000);
    expect(sent).toEqual(['ready', 'keep-draft:1', `save-draft:1:${original}`]);
    expect(draft.value).toBe(original);
  });

  it('resumes a queued checkpoint skipped in Private only when Writing is available again', () => {
    const { dom, edit, render, sent, el, click } = timedPad();
    dom.draftRecovery(true, { revision: 8, text: 'saved', transferId }, '');
    click('writingButton');
    edit(original);
    vi.advanceTimersByTime(750);
    const queued = `save-draft:9:${original}`;
    expect(sent).toEqual(['ready', `match-draft:8:${transferId}`, queued]);
    render(true, true, { readers: [{ id: '7', current: true, private: true, blank: true }] });
    dom.draftCheckpoint(9, 8, true);
    expect(el('scratch').hidden).toBe(true);
    expect(el('draftPanel').hidden).toBe(true);
    vi.advanceTimersByTime(6000);
    render(false, false);
    vi.advanceTimersByTime(6000);
    expect(el('scratch').hidden).toBe(true);
    render(true, true);
    vi.advanceTimersByTime(749);
    expect(sent).toHaveLength(3);
    vi.advanceTimersByTime(1);
    expect(sent.slice(3)).toEqual([queued]);
    dom.draftRecovery(true, null, 'Saving failed.');
    dom.draftCheckpoint(9, 8, false);
    render(false, false);
    render(true, true);
    vi.advanceTimersByTime(6000);
    expect(el('retryDraft').hidden).toBe(false);
    expect(sent).toHaveLength(4);
  });

  it('resumes a late deferral after Writing is enabled and never replays an older edit', () => {
    const { dom, edit, render, sent } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('first');
    vi.advanceTimersByTime(750);
    render(false, false);
    render(true, true);
    dom.draftCheckpoint(1, 0, true);
    vi.advanceTimersByTime(750);
    expect(sent).toEqual(['ready', 'save-draft:1:first', 'save-draft:1:first']);
    edit('latest');
    vi.advanceTimersByTime(750);
    dom.draftCheckpoint(1, 0, true);
    dom.draftCheckpoint(2, 2);
    vi.advanceTimersByTime(6000);
    expect(sent.slice(3)).toEqual(['save-draft:2:latest']);
  });

  it('does not requeue a deferred checkpoint after Studio confirms the same revision is durable', () => {
    const { dom, edit, sent, click } = timedPad();
    dom.draftRecovery(true, null, '');
    edit('sent');
    click('sendDraftStudio');
    dom.draftReceipt(1, true, 'Saved.', true);
    dom.draftCheckpoint(1, 0, true);
    vi.advanceTimersByTime(6000);
    expect(sent).toEqual(['ready', 'save-draft:1:sent', 'send-draft-studio:1:sent', 'ack-draft:1']);
  });

  it.each(['window', 'all', 'projects', 'sites', 'downloads'] as const)(
    'flushes before %s and keeps Browser open before sending an exact draft without copying it',
    (mode) => {
      const { dom, draft, click, edit, sent, copied, el } = timedPad();
      const text = '  : \n' + original + '\n  ';
      dom.draftRecovery(true, null, '');
      edit(text);
      dom.checkDraft(mode);
      expect(sent).toEqual(['ready', `save-draft:1:${text}`]);
      expect(el('sendDraftOnClose').hidden).toBe(false);
      click('sendDraftOnClose');
      expect(el('closeDraft').hasAttribute('open')).toBe(false);
      vi.advanceTimersByTime(6000);
      expect(sent.slice(2)).toEqual(['keep-draft:1', `send-draft-studio:1:${text}`]);
      dom.draftReceipt(1, false, 'Studio could not keep this draft.', false);
      expect(el('draftNotice').textContent).toContain('Studio could not keep this draft.');
      expect(draft.value).toBe(text);
      expect(copied).toEqual([]);
    },
  );

  it('reports a live prompt every second and ignores old replies and cancellations', () => {
    const { dom, el, edit, click, sent } = timedPad();
    edit('draft');
    dom.checkDraft('window', '', '42', true);
    const oldDiscard = el('discardDraft').onclick!;
    vi.advanceTimersByTime(2999);
    expect(sent).toEqual(['ready', 'asking-draft:42', 'asking-draft:42', 'asking-draft:42']);
    dom.cancelDraftClose('42');
    vi.advanceTimersByTime(3000);
    expect(sent).toHaveLength(4);
    dom.checkDraft('window', '', '43', true);
    dom.cancelDraftClose('42');
    oldDiscard.call(el('discardDraft'), new dom.MouseEvent('click'));
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    vi.advanceTimersByTime(1000);
    click('keepDraft');
    vi.advanceTimersByTime(2000);
    expect(sent.slice(4)).toEqual(['asking-draft:43', 'asking-draft:43', 'keep-draft:43']);
    dom.checkDraft('window', '', '44', true);
    click('discardDraft');
    vi.advanceTimersByTime(2000);
    expect(sent.slice(7)).toEqual(['asking-draft:44', 'discard-draft:44:0']);
  });

  it.each(['', original])('freezes an owner exit before posting approval and releases only its token: %j', (text) => {
    const { dom, draft, edit, click, render, sent } = timedPad();
    const body = dom.document.body;
    const approvals: boolean[] = [];
    Object.assign(dom, {
      ipc: {
        postMessage(command: string) {
          if (command.startsWith('discard-draft:')) approvals.push(body.inert && draft.readOnly);
          sent.push(command);
        },
      },
    });
    if (text) edit(text);
    dom.checkDraft('window', '', '101', true);
    if (text) click('discardDraft');
    expect(approvals).toEqual([true]);
    render(true, true);
    dom.checkDraft('window', '', '102', true);
    dom.cancelDraftClose('102');
    vi.advanceTimersByTime(3000);
    expect(body.inert).toBe(true);
    expect(draft.readOnly).toBe(true);
    expect(sent.slice(1)).toEqual(text ? ['asking-draft:101', 'discard-draft:101:0'] : ['discard-draft:101:0']);
    dom.cancelDraftClose('101');
    expect(body.inert).toBe(false);
    expect(draft.readOnly).toBe(false);
    expect(draft.value).toBe(text);
    dom.checkDraft();
    if (text) click('discardDraft');
    expect(approvals).toEqual([true, false]);
  });

  it('keeps a pending suggestion and draft available to copy after cancelling a frozen exit', () => {
    const { dom, el, select, click, reply, draft, copied } = timedPad();
    select();
    click('reviewDraft');
    click('generate');
    reply();
    dom.checkDraft('window', '', '11', true);
    click('discardDraft');
    expect(el('rewritePopup').inert).toBe(true);
    const suggestionField = el('suggestion') as HTMLTextAreaElement;
    expect(suggestionField.readOnly).toBe(true);
    click('replaceText');
    expect(draft.value).toBe(original);
    dom.ownerDisconnected();
    expect(dom.document.body.inert).toBe(true);
    dom.cancelDraftClose('11');
    expect(el('rewritePopup').inert).toBe(false);
    expect(suggestionField.readOnly).toBe(false);
    click('copySuggestion');
    click('cancelRewrite');
    click('copyDraft');
    expect(copied).toEqual([suggestion, original]);
    expect(draft.readOnly).toBe(false);
  });

  it('withdraws Send from an open prompt and future prompts without losing edits or copy after a tab switch', () => {
    const { dom, el, edit, draft, click, sent, render, copied } = setup();
    edit(original);
    dom.checkDraft();
    expect(el('sendDraftOnClose').hidden).toBe(false);
    el('sendDraftOnClose').focus();
    dom.ownerDisconnected();
    expect(dom.document.activeElement === el('keepDraft')).toBe(true);
    const keepAndCopy = () => {
      expect(el('sendDraftOnClose').hidden).toBe(true);
      expect(el('closeDraft').textContent).toMatch(/copy unsaved work/i);
      expect(el('closeDraftMessage').textContent).not.toContain('Send to Studio');
      click('sendDraftOnClose');
      click('keepDraft');
      click('writingButton');
      expect(el('sendDraftStudio').hidden).toBe(true);
      click('sendDraftStudio');
      expect(draft.readOnly).toBe(false);
      click('copyDraft');
    };
    keepAndCopy();
    edit(original + '!');
    render(true, true, { readers: [{ id: '7', current: true, private: true, blank: true }] });
    render(true, true);
    dom.checkDraft('sites');
    keepAndCopy();
    expect(copied).toEqual([original, original + '!']);
    expect(sent).toEqual(['ready', 'keep-draft:1', 'keep-draft:2']);
  });

  it('cancels a parent close without approving it or reusing an earlier discard', () => {
    const { dom, el, click, sent, edit } = setup();
    edit(original);
    dom.checkDraft('reload');
    expect(el('sendDraftOnClose').hidden).toBe(true);
    click('discardDraft');
    dom.checkDraft();
    dom.cancelDraftClose('2');
    click('discardDraft');
    expect(el('closeDraft').hasAttribute('open')).toBe(false);
    expect(sent).toEqual(['ready', 'discard-draft:1:0']);
    dom.checkDraft();
    el('closeDraft').dispatchEvent(new dom.Event('cancel', { cancelable: true }));
    expect(sent.at(-1)).toBe('keep-draft:3');
  });

  it('asks before discarding a draft even when the writing box is hidden', async () => {
    const { dom, select, click, draft, sent, el } = setup();
    select();
    click('hideDraft');
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    click('keepDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(sent.at(-1)).toBe('keep-draft:1');
    expect(draft.value).toBe(original);
    dom.checkDraft();
    click('discardDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(el('closeDraft').hasAttribute('open')).toBe(false);
    expect(sent).toEqual(['ready', 'keep-draft:1', 'discard-draft:2:0']);
  });

  it('only skips an empty draft check when no practice replies need protection', () => {
    const { dom, sent, el } = setup();
    dom.checkDraft();
    expect(el('closeDraft').hasAttribute('open')).toBe(false);
    expect(sent).toEqual(['ready', 'discard-draft:1:0']);
  });

  it.each(['window', 'studio', 'downloads'] as const)('protects unconfirmed page text on %s even without a draft', (mode) => {
    const { dom, sent, el, click } = setup();
    dom.checkDraft(mode, '', '42', true, true);
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    expect(el('closeDraftMessage').textContent).toContain('Markdown Studio');
    if (mode === 'downloads') expect(el('closeDraftMessage').textContent).toContain('Unfinished files');
    expect(dom.document.activeElement).toBe(el('keepDraft'));
    click('keepDraft');
    expect(sent).toEqual(['ready', 'asking-draft:42', 'keep-draft:42']);
  });

  it('keeps a page awake until the person accepts losing its unsaved work', async () => {
    const { dom, sent, el, click } = setup();
    dom.checkDraft('sleep', 'https://example.org');
    expect(el('closeDraftMessage').textContent).toMatch(/example.org.*unsaved/);
    expect(dom.document.activeElement).toBe(el('keepDraft'));
    expect(sent).toEqual(['ready']);
    click('keepDraft');
    await dom.happyDOM.waitUntilComplete();
    dom.checkDraft('sleep', 'https://example.org');
    expect(el('discardDraft').textContent).toBe('Put to sleep');
    click('discardDraft');
    expect(sent).toEqual(['ready', 'keep-draft:1', 'discard-draft:2:0']);
  });

  it('keeps the group open by default and explains what will be saved', () => {
    const { dom, sent, el, click } = setup();
    dom.checkDraft('keep-group');
    expect(el('closeDraftMessage').textContent).toMatch(/addresses.*unsaved/);
    expect(dom.document.activeElement).toBe(el('keepDraft'));
    click('keepDraft');
    expect(sent).toEqual(['ready', 'keep-draft:1']);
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
    expect(sent).toEqual(['ready', 'keep-draft:1']);
    dom.checkDraft('reset-session', 'Session 4');
    click('discardDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(sent).toEqual(['ready', 'keep-draft:1', 'discard-draft:2:0']);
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
      expect(sent).toEqual(['ready', 'discard-draft:1:0']);
      draft.value = original;
      dom.checkDraft(mode);
      dom.checkDraft('window');
      expect(el('closeDraftTitle').textContent).toContain('download');
      click('keepDraft');
      await dom.happyDOM.waitUntilComplete();
      expect(sent).toEqual(['ready', 'discard-draft:1:0', 'keep-draft:2']);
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
    expect(sent).toEqual(['ready', 'keep-draft:1']);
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
      expect(sent).toEqual(['ready', 'discard-draft:1:0']);
      draft.value = original;
      dom.checkDraft(mode);
      expect(el('closeDraft').hasAttribute('open')).toBe(true);
      expect(el('closeDraft').textContent?.includes('Browser draft')).toBe(mode === 'all');
      click('keepDraft');
      await dom.happyDOM.waitUntilComplete();
      expect(sent).toEqual(['ready', 'discard-draft:1:0', 'keep-draft:2']);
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
    dom.rewriteSelection({ text: selection, editable: true });
    expect(el('provider').hidden).toBe(true);
    expect(el('modelHint').hidden).toBe(true);
    expect(sent).toEqual(['ready']);
  });

  it('offers only the actions for the selected mode and clears model-only results on switching back', () => {
    const { dom, select, click, el, sent, localModel, reply } = setup();
    select();
    click('reviewDraft');
    const action = el<HTMLSelectElement>('rewriteAction');
    const choices = () => Array.from(action.querySelectorAll<HTMLOptionElement>('option:not([hidden])'), (item) => item.value);
    expect(choices()).toEqual(['rewrite', 'shorten']);
    localModel().value = 'example';
    expect(choices()).toEqual(['rewrite', 'shorten', 'grammar', 'professional', 'friendly', 'expand', 'translate', 'custom']);
    action.value = 'friendly';
    action.dispatchEvent(new dom.Event('change'));
    click('generate');
    reply();
    const provider = el<HTMLSelectElement>('provider');
    provider.value = 'basic';
    provider.dispatchEvent(new dom.Event('change'));
    expect(choices()).toEqual(['rewrite', 'shorten']);
    expect(action.value).toBe('rewrite');
    expect(el('suggestionField').hidden).toBe(true);
    expect(el('wordDiff').textContent).toBe('');
    expect(el('replaceText').hidden).toBe(true);
    expect(sent).toHaveLength(2);
  });

  it.each([false, true])('returns focus to a visible Writing opener after hiding the draft (pinned: %s)', (pinWriting) => {
    const { dom, render, click, el } = setup();
    render(true, true, { pinWriting });
    click('writingButton');
    el('hideDraft').focus();
    click('hideDraft');
    expect(dom.document.activeElement).toBe(el(pinWriting ? 'pinWriter' : 'moreTools'));
    if (pinWriting) {
      el('pinWriter').style.display = 'none';
      click('writingButton');
      click('hideDraft');
      expect(dom.document.activeElement).toBe(el('moreTools'));
    }
  });

  it('focuses Cancel while generating and restores Generate on failure unless focus moved', () => {
    const { dom, select, click, el, reply } = setup();
    select();
    click('reviewDraft');
    click('generate');
    expect(dom.document.activeElement).toBe(el('cancelRewrite'));
    reply('', 'Failed.');
    expect(dom.document.activeElement).toBe(el('generate'));
    for (const text of ['', suggestion]) {
      click('generate');
      el('originalText').focus();
      reply(text);
      expect(dom.document.activeElement).toBe(el('originalText'));
    }
  });

  it('focuses the action and then the editable suggestion, with removed words before their replacements', () => {
    const { dom, select, click, el, draft, reply, sent } = setup();
    select();
    click('reviewDraft');
    expect(dom.document.activeElement).toBe(el('rewriteAction'));
    click('generate');
    reply(selection.replace('friday', 'Monday'));
    expect(dom.document.activeElement).toBe(el('suggestion'));
    const diff = el('wordDiff');
    expect(diff.tabIndex).toBe(0);
    expect(diff.querySelector('del')?.textContent).toBe('friday');
    expect(diff.querySelector('del + ins')?.textContent).toBe('Monday');
    el('rewritePopup').dispatchEvent(new dom.Event('cancel', { cancelable: true }));
    expect(dom.document.activeElement).toBe(draft);
    expect(draft.value).toBe(original);
    expect(sent.at(-1)).toBe('cancel-writing');
  });

  it('starts at the beginning of a long suggestion and explains when it cannot highlight the changes', () => {
    const { select, click, el, draft, reply } = setup();
    select();
    click('reviewDraft');
    click('generate');
    const text = 'one two three four '.repeat(1000);
    reply(text);
    const result = el<HTMLTextAreaElement>('suggestion');
    expect(result.value).toBe(text);
    expect(result.selectionStart).toBe(0);
    expect(el('wordDiff').textContent).toContain('Too much text to highlight');
    expect(draft.value).toBe(original);
  });

  it('does not echo a blocked selection in the review panel or enable it by changing mode', () => {
    const { dom, el, localModel, sent } = setup();
    dom.rewriteSelection({ text: 'api_key: example', editable: true, site: true });
    expect(el<HTMLTextAreaElement>('originalText').value).toBe('');
    localModel();
    expect(el('writerNotice').textContent).toMatch(/private/);
    expect(el<HTMLButtonElement>('generate').disabled).toBe(true);
    expect(sent).toEqual(['ready']);
  });

  it('copies only the selected passage unless Copy draft is chosen', () => {
    const { dom, select, draft, click, copied, sent } = setup();
    select();
    draft.dispatchEvent(new dom.MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
    click('copySelection');
    expect(copied).toEqual([selection]);
    click('copyDraft');
    expect(copied).toEqual([selection, original]);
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

  it('shortens offline, updates the difference as edited and undoes only the accepted passage', () => {
    const { dom, select, draft, el, click, copied, sent, reply } = setup(true, false);
    select();
    draft.dispatchEvent(new dom.MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
    click('shorten');
    expect(el<HTMLTextAreaElement>('originalText').value).toBe(selection);
    expect(el<HTMLSelectElement>('rewriteAction').value).toBe('shorten');
    expect(sent).toEqual(['ready']);
    click('generate');
    const request = 'rewrite:' + JSON.stringify({ text: selection, action: 'shorten', model: '' });
    expect(sent).toEqual(['ready', request]);
    reply('Please check this payment before Friday');
    const result = el<HTMLTextAreaElement>('suggestion');
    const diff = el('wordDiff');
    expect(result.readOnly).toBe(false);
    expect(diff.querySelector('del')).not.toBeNull();
    expect(diff.textContent).toContain('Friday');
    const edited = 'Check <b>€15</b> on Monday.';
    result.value = edited;
    result.dispatchEvent(new dom.Event('input'));
    expect(diff.textContent).not.toContain('Friday');
    expect(diff.textContent).toContain('<b>€15</b>');
    expect(diff.querySelector('b')).toBeNull();
    expect(el('newDetails').textContent).toContain('Monday');
    expect(copied).toEqual([]);
    click('copySuggestion');
    expect(copied).toEqual([edited]);
    expect(draft.value).toBe(original);
    click('replaceText');
    expect(draft.value).toBe(original.replace(selection, edited));
    expect(el<HTMLButtonElement>('undoDraft').disabled).toBe(false);
    // The simulated textarea selects through the end of the draft for 'select'.
    // Check the requested range as well as the restored value.
    const undo = vi.spyOn(draft, 'setRangeText');
    const start = original.indexOf(selection);
    click('undoDraft');
    expect(undo).toHaveBeenCalledExactlyOnceWith(selection, start, start + edited.length, 'select');
    expect(draft.value).toBe(original);
    expect(el<HTMLButtonElement>('undoDraft').disabled).toBe(true);
    expect(sent).toEqual(['ready', request]);
  });

  it('refuses a different occurrence of the same words even after a suggestion is ready', () => {
    const { select, click, draft, sent, copied, reply } = setup();
    select();
    const repeated = selection + '\n' + selection;
    draft.value = repeated;
    draft.setSelectionRange(0, selection.length);
    click('reviewDraft');
    click('generate');
    reply();
    draft.setSelectionRange(selection.length + 1, repeated.length);
    click('replaceText');
    click('generate');
    expect(draft.value).toBe(repeated);
    expect(sent).toHaveLength(2);
    click('copySuggestion');
    expect(copied).toEqual([suggestion]);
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

  it('regenerates from the reviewed selection and keeps a manual edit when the model fails', () => {
    const { dom, select, click, draft, el, localModel, sent, reply, copied } = setup();
    select();
    click('reviewDraft');
    localModel().value = 'example:1b';
    click('generate');
    reply();
    const result = el<HTMLTextAreaElement>('suggestion');
    const edited = 'Please check on Monday.';
    result.value = edited;
    result.dispatchEvent(new dom.Event('input'));
    click('generate');
    expect(result.readOnly).toBe(true);
    click('replaceText');
    click('copySuggestion');
    expect(copied).toEqual([]);
    reply('', 'Local generation timed out.');
    const request = 'rewrite:' + JSON.stringify({ text: selection, action: 'rewrite', model: 'example:1b' });
    expect(sent).toEqual(['ready', request, request]);
    expect(el('writerNotice').textContent).toContain('timed out');
    expect(result.readOnly).toBe(false);
    expect(result.value).toBe(edited);
    click('copySuggestion');
    expect(copied).toEqual([edited]);
    expect(draft.value).toBe(original);
  });

  it('refuses site review in a Private tab and drops the previous local model choice', () => {
    const { dom, render, el, click, sent, localModel, reply } = setup();
    const site = (isPrivate: boolean) =>
      render(true, true, {
        active: 'Web',
        siteSelection: true,
        readers: [{ id: '7', current: true, live: true, loaded: true, private: isPrivate, title: 'example.org' }],
      });
    const review = { text: selection, editable: true, site: true };
    site(false);
    dom.rewriteSelection(review);
    expect(el('rewritePopup').hasAttribute('open')).toBe(true);
    localModel().value = 'example:1b';
    site(true);
    dom.rewriteSelection(review);
    click('generate');
    reply();
    click('replaceText');
    expect(el('writingButton').hidden).toBe(true);
    expect(el('rewritePopup').hasAttribute('open')).toBe(false);
    expect(el<HTMLTextAreaElement>('originalText').value).toBe('');
    expect(el<HTMLTextAreaElement>('suggestion').value).toBe('');
    site(false);
    dom.rewriteSelection(review);
    expect(el<HTMLSelectElement>('provider').value).toBe('basic');
    expect(el<HTMLInputElement>('modelName').value).toBe('');
    expect(sent).toEqual(['ready']);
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
    const { dom, click, el, reply, sent, copied } = setup();
    dom.rewriteSelection({ text: selection, editable: false });
    click('generate');
    reply();
    expect(el('copySuggestion').hidden).toBe(false);
    expect(el('replaceText').hidden).toBe(true);
    click('copySuggestion');
    expect(copied).toEqual([suggestion]);
    click('replaceText');
    click('cancelRewrite');
    expect(sent.at(-1)).toBe('dismiss');
    dom.rewriteSelection({ text: selection, editable: true });
    click('generate');
    reply();
    expect(sent.some((message) => message.startsWith('replace:'))).toBe(false);
    click('replaceText');
    expect(sent.at(-1)).toBe('replace:' + suggestion);
  });

  it.each(['sites', 'reload-site'] as const)('protects interactive sessions on %s', async (mode) => {
    const { dom, el, click, sent } = setup();
    dom.checkDraft(mode);
    expect(el('closeDraft').hasAttribute('open')).toBe(true);
    expect(el('closeDraft').textContent).toContain('unsaved');
    expect(el('closeDraft').textContent).not.toMatch(/practice|project/);
    click('keepDraft');
    await dom.happyDOM.waitUntilComplete();
    expect(sent).toEqual(['ready', 'keep-draft:1']);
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
    const { dom, click, el, reply, sent, copied } = setup();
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
    click('copySuggestion');
    expect(copied).toEqual([suggestion]);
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

  it('keeps the focused draft menu action and selection across a resize', () => {
    const { dom, draft, select, el } = setup();
    dom.happyDOM.setViewport({ width: 1280, height: 720 });
    select();
    draft.dispatchEvent(new dom.MouseEvent('contextmenu', { clientX: 652, clientY: 218, cancelable: true }));
    el('phrase').dispatchEvent(new dom.KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
    dom.happyDOM.setViewport({ width: 560, height: 400 });
    expect(dom.document.activeElement).toBe(el('shorten'));
    el('shorten').click();
    expect(dom.document.activeElement).toBe(el('rewriteAction'));
    expect(el<HTMLSelectElement>('rewriteAction').value).toBe('shorten');
    expect(el<HTMLTextAreaElement>('originalText').value).toBe(selection);
  });

  it('supports Send to Markdown Studio, engine badge, word-level diff, and one-click Offline Rules fallback', () => {
    const { dom, el, click, draft, sent } = setup(true, true);
    click('writingButton');
    draft.value = 'can you please send the report on monday';
    draft.dispatchEvent(new dom.Event('input'));

    click('sendDraftStudio');
    expect(sent.at(-1)).toBe('send-draft-studio:1:can you please send the report on monday');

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

    click('cancelRewrite');
    draft.setSelectionRange(0, draft.value.length);
    click('reviewDraft');
    expect(el('fallbackRules').hidden).toBe(true);
    click('generate');
    dom.rewriteResult({ text: '', error: 'Local Ollama is not running.' });
    click('generate');
    const requests = sent.length;
    click('fallbackRules');
    expect(sent).toHaveLength(requests);
    expect(provider.value).toBe('local');
    dom.rewriteResult({ text: '', error: 'Local Ollama is not running.' });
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
