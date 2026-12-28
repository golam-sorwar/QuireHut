import { flushPromises, type VueWrapper } from '@vue/test-utils';

/** Chooses from a menu above the requests, as a person does. */
export async function fromMenu(w: VueWrapper<any>, title: string, name: string) {
  await w.get('[data-title="' + title + '"]').trigger('click');
  const entry = w.findAll('.functions button').find((b) => b.text().trim().startsWith(name));
  if (!entry) throw new Error('No “' + name + '” in ' + title);
  await entry.trigger('click');
  await flushPromises();
}
