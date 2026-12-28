// @vitest-environment node
import { Window, type HTMLInputElement, type HTMLTextAreaElement } from 'happy-dom';
import { describe, expect, it, onTestFinished, vi } from 'vitest';
import selection from '../src-tauri/src/browser/selection.js?raw';

const before = 'Before 🌿 ';
const phrase = 'Ágata, বাংলা, مرحبا 👩🏽‍💻';
const after = ' €50 after';
const original = before + phrase + after;

function setup(markup = '<textarea></textarea>') {
  const block = (): never => {
    throw new Error('Reviewing a field cannot contact a site or model.');
  };
  const dom = new Window({
    url: 'https://form.example.org/reply',
    settings: {
      disableJavaScriptFileLoading: true,
      fetch: { interceptor: { beforeAsyncRequest: block, beforeSyncRequest: block } },
    },
  }) as Window & { qhFinish?: (value: string | null) => boolean };
  onTestFinished(() => dom.close());
  const { document } = dom;
  document.write('<form>' + markup + '<button type="button">Other</button></form>');
  const field = document.querySelector<HTMLInputElement | HTMLTextAreaElement>('input, textarea')!;
  field.focus();
  field.value = original;
  field.setSelectionRange(before.length, before.length + phrase.length);
  // Only the native editing command is simulated. The real selection script
  // checks the active field and its final value on every replacement.
  const insert = vi.fn((command: string, show: boolean, text: string) => {
    if (command !== 'insertText' || show || document.activeElement !== field) throw new Error('Unexpected editor operation');
    field.setRangeText(text);
    return true;
  });
  Object.assign(document, { execCommand: insert });
  const capture = () => dom.eval(selection);
  const finish = (text: string | null) => dom.qhFinish?.(text);
  return { dom, document, field, insert, capture, finish };
}

describe('Website writing selections', () => {
  it.each(['<textarea></textarea>', '<input type="text">'])('replaces only the Unicode selection once in %s', (markup) => {
    const { document, field, insert, capture, finish } = setup(markup);
    const suggestion = 'প্রস্তাব <b>£50</b> 📝';
    expect(capture()).toBe(phrase);
    expect(insert).not.toHaveBeenCalled();
    expect(finish(suggestion)).toBe(true);
    expect(insert).toHaveBeenCalledExactlyOnceWith('insertText', false, suggestion);
    expect(field.value).toBe(before + suggestion + after);
    expect(document.querySelector('b')).toBeNull();
    expect(finish('Late')).toBeUndefined();
    expect(insert).toHaveBeenCalledTimes(1);
  });

  it('discards a cancelled or hidden selection without affecting another tab', () => {
    const first = setup();
    const second = setup();
    expect(first.capture()).toBe(phrase);
    expect(second.capture()).toBe(phrase);
    expect(first.finish(null)).toBe(false);
    expect(first.finish('Late')).toBeUndefined();
    expect(first.capture()).toBe(phrase);
    first.dom.dispatchEvent(new first.dom.Event('pagehide'));
    expect(first.finish('Late')).toBeUndefined();
    expect(first.insert).not.toHaveBeenCalled();
    expect(first.field.value).toBe(original);
    expect(second.finish('New')).toBe(true);
    expect(second.field.value).toBe(before + 'New' + after);
  });

  it.each(['focus', 'location', 'selection', 'value', 'input', 'readonly', 'remove', 'sensitive'])(
    'leaves a stale field untouched after a change to %s',
    (reason) => {
      const { dom, document, field, insert, capture, finish } = setup();
      expect(capture()).toBe(phrase);
      if (reason === 'focus') document.querySelector('button')!.focus();
      if (reason === 'location') dom.history.pushState(null, '', '/other');
      if (reason === 'selection') field.setSelectionRange(0, 3);
      if (reason === 'value') {
        field.value = original + ' changed';
        field.setSelectionRange(before.length, before.length + phrase.length);
      }
      if (reason === 'input') field.dispatchEvent(new dom.Event('input'));
      if (reason === 'readonly') field.readOnly = true;
      if (reason === 'remove') field.remove();
      if (reason === 'sensitive') field.setAttribute('autocomplete', 'one-time-code');
      const current = field.value;
      expect(finish('Late')).toBe(false);
      expect(finish('Retry')).toBeUndefined();
      expect(field.value).toBe(current);
      expect(insert).not.toHaveBeenCalled();
    },
  );

  it.each([
    '<input type="password">',
    '<input autocomplete="one-time-code">',
    '<input autocomplete="cc-number">',
    '<label for="reference">Payment card</label><input id="reference">',
    '<span id="one">Security code</span><span id="two">Required</span><textarea aria-labelledby="two one"></textarea>',
    '<textarea aria-label="Security code"></textarea>',
    '<input name="access_token">',
    '<input placeholder="Bank account">',
    '<textarea readonly></textarea>',
    '<input disabled>',
    '<div hidden><textarea></textarea></div>',
    '<div inert><input></div>',
    '<input><input type="password">',
    '<input><input autocomplete="cc-csc">',
  ])('does not capture text from %s', (markup) => {
    const { capture, finish, insert } = setup(markup);
    expect(capture()).toBe('');
    expect(finish('Ignored')).toBeUndefined();
    expect(insert).not.toHaveBeenCalled();
  });

  it('rejects empty or oversized ranges and refuses text a field would truncate', () => {
    const { field, capture, finish, insert } = setup('<input>');
    field.setSelectionRange(1, 1);
    expect(capture()).toBe('');
    field.value = '   ';
    field.select();
    expect(capture()).toBe('');
    field.value = 'a'.repeat(16385);
    field.select();
    expect(capture()).toBe('');
    field.value = 'abc';
    field.select();
    expect(capture()).toBe('abc');
    expect(finish('two\nlines')).toBe(false);
    field.maxLength = 3;
    expect(capture()).toBe('abc');
    expect(finish('four')).toBe(false);
    expect(insert).not.toHaveBeenCalled();
  });

  it('checks what the editor wrote even when its command reports success', () => {
    const { field, capture, finish, insert } = setup();
    insert.mockReturnValueOnce(true);
    expect(capture()).toBe(phrase);
    expect(finish('New')).toBe(false);
    expect(field.value).toBe(original);
    expect(finish('Retry')).toBeUndefined();
  });
});
