import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import { nextTick } from 'vue';
import StudioEditor from '@/components/studio/StudioEditor.vue';
import JsonStudio from '@/components/studio/JsonStudio.vue';
import { indexDocument, parse } from '@/lib/studio/document';

it('keeps the draft on this computer and brings it back when the studio is built again', async () => {
  localStorage.clear();
  try {
    const first = mount(JsonStudio, { props: { initial: 'structured' } });
    await first.get<HTMLTextAreaElement>('#u01-input').setValue('{"kept":true}');
    await nextTick();
    expect(localStorage.getItem('quirehut.json.draft.structured')).toContain('kept');
    first.unmount();
    // A fresh studio offers the draft instead of filling itself in.
    const second = mount(JsonStudio, { props: { initial: 'structured' } });
    expect(second.get<HTMLTextAreaElement>('#u01-input').element.value).toBe('');
    await second.get('[data-testid="restore-draft-btn"]').trigger('click');
    expect(second.get<HTMLTextAreaElement>('#u01-input').element.value).toBe('{"kept":true}');
    // Clearing the input lets go of the draft, and the next studio offers nothing.
    await second.get<HTMLTextAreaElement>('#u01-input').setValue('');
    await nextTick();
    expect(localStorage.getItem('quirehut.json.draft.structured')).toBe(null);
    second.unmount();
    const third = mount(JsonStudio, { props: { initial: 'structured' } });
    expect(third.find('[data-testid="draft-offer"]').exists()).toBe(false);
    third.unmount();
  } finally {
    localStorage.clear();
  }
});

it('saves a schema under a name on this computer and loads or forgets it from the options', async () => {
  localStorage.clear();
  try {
    const w = mount(JsonStudio, { props: { initial: 'structured' } });
    await w.get('[aria-controls="json-studio-options"]').trigger('click');
    const schema = w.get<HTMLTextAreaElement>('[aria-label="Local JSON Schema"]');
    await schema.setValue('{"type":"object"}');
    await w.get<HTMLInputElement>('[aria-label="Name for the schema"]').setValue('Invoice');
    const save = w.findAll('button').find((b) => b.text() === 'Save')!;
    await save.trigger('click');
    expect(w.text()).toContain('Saved “Invoice”');
    // Another schema in the box is replaced by the saved one on request.
    await schema.setValue('[]');
    await w.get<HTMLSelectElement>('[aria-label="Saved schemas"]').setValue('Invoice');
    expect(schema.element.value).toBe('{"type":"object"}');
    const forget = w.findAll('button').find((b) => b.text() === 'Forget')!;
    await forget.trigger('click');
    expect(w.text()).toContain('Forgot “Invoice”');
    expect(localStorage.getItem('quirehut.shared-schemas')).toBe('[]');
    w.unmount();
  } finally {
    localStorage.clear();
  }
});

it('offers the keys and listed values of the local schema at the caret and inserts the chosen one', async () => {
  localStorage.clear();
  try {
    const w = mount(JsonStudio, { props: { initial: 'structured' } });
    await w.get<HTMLTextAreaElement>('#u01-input').setValue('{"id":1}');
    await w.get('[aria-controls="json-studio-options"]').trigger('click');
    await w
      .get<HTMLTextAreaElement>('[aria-label="Local JSON Schema"]')
      .setValue(JSON.stringify({ type: 'object', properties: { id: {}, note: { enum: ['plain', 'rich'] } } }));
    await w.get('[aria-controls="json-studio-options"]').trigger('click');
    const input = w.get<HTMLInputElement>('#u01-input');
    input.element.setSelectionRange(1, 1);
    await input.trigger('keyup');
    const bar = w.get('[data-testid="schema-suggestions"]');
    expect(bar.text()).toContain('note');
    await bar.get('button').trigger('click');
    expect(input.element.value).toBe('{"note": "id":1}');
    await nextTick();
    expect(input.element.selectionStart).toBe('{"note": '.length);
    w.unmount();
  } finally {
    localStorage.clear();
  }
});

it('folds two regions of one document and lets go of one while the other stays folded', async () => {
  const text = '{"a":{"one":1,"two":2},"b":{"three":3,"four":4}}';
  const w = mount(StudioEditor, {
    props: { id: 'fold-test', label: 'Input', text, wrap: false, rows: indexDocument(text, parse(text)) },
  });
  const area = w.get<HTMLTextAreaElement>('textarea');
  area.element.setSelectionRange(text.indexOf('one'), text.indexOf('one'));
  await area.trigger('keyup');
  await w.vm.foldHere();
  await nextTick();
  expect(area.element.value).toContain('…');
  expect(area.element.value).not.toContain('"one":1');
  // The caret of the second region sits in the shown text, so it lands past the first fold mark.
  const shown = area.element.value;
  area.element.setSelectionRange(shown.indexOf('three'), shown.indexOf('three'));
  await area.trigger('keyup');
  await w.vm.foldHere();
  await nextTick();
  expect(area.element.value.split('…')).toHaveLength(3);
  expect(area.element.value).not.toContain('"three":3');
  // Choosing the first mark again unfolds that region only.
  const both = area.element.value;
  area.element.setSelectionRange(both.indexOf('…'), both.indexOf('…'));
  await area.trigger('keyup');
  await w.vm.foldHere();
  await nextTick();
  expect(area.element.value).toContain('"one":1');
  expect(area.element.value).not.toContain('"three":3');
  w.unmount();
});
