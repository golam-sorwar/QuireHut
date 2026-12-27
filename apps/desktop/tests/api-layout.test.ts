import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import StudioEditor from '@/components/studio/StudioEditor.vue';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
it('marks missing body variables without changing editable JSON or exposing values', async () => {
  const text = '{\r\n "id": "{{student}}", "group": {{ group }}, "left":"{{unknown}}"\r\n}';
  const view = mount(StudioEditor, { props: { id: 'test', label: 'Body', text, wrap: false, missingVariables: ['unknown'] } });
  expect(view.get('.paint').text()).toBe(text.replaceAll('\r\n', '\n'));
  expect(
    view
      .findAll('.variable.missing')
      .map((s) => s.text())
      .join(''),
  ).toBe('{{unknown}}');
  expect(view.get('textarea').element.value).toBe(text.replaceAll('\r\n', '\n'));
  await view.setProps({ missingVariables: [] });
  expect(view.find('.missing').exists()).toBe(false);
  view.unmount();
});
it('shows only measured intervals on a single response timeline', async () => {
  const view = mount(SendRequest, {
    props: {
      environment: 'local',
      previous: null,
      busy: false,
      problem: '',
      curl: '',
      checks: [],
      response: { status: 307, bytes: 0, elapsed: 51, connect: 0, wait: 50, receive: 1, body: '', headers: [] },
    },
  });
  expect(view.get('.status').text()).toContain('307 Temporary redirect');
  await view
    .findAll('button')
    .find((b) => b.text() === 'Time')!
    .trigger('click');
  expect(view.findAll('.timing span').map((s) => (s.element as HTMLElement).style.flexGrow)).toEqual(['0', '50', '1']);
  expect(view.text()).toContain('connect · 0 ms');
  view.unmount();
});
