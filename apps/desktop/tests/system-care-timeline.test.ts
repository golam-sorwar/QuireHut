import { it, expect } from 'vitest';
import { noteChange, recordChange, timeline } from '@/lib/system-care/timeline';
it('retains only session counts and action kinds without names, paths, commands or grants', () => {
  timeline.value = [];
  recordChange({ do: 'careHistory', action: 'preview' }, null);
  expect(timeline.value).toHaveLength(0);
  recordChange(
    { do: 'careApply', plan: 'secret-plan', items: ['secret-one', 'secret-two'] },
    {
      batch: 'secret',
      outcomes: [
        { id: 'secret-one', status: 'moved', name: 'secret' },
        { id: 'secret-two', status: 'skipped' },
      ],
    },
  );
  expect(timeline.value[0]).toMatchObject({ kind: 'held', completed: 1, total: 2 });
  recordChange(
    { do: 'careTidyUndo', batch: 'secret', items: ['secret-one'] },
    { items: [{ name: 'secret', status: 'restored' }] },
  );
  expect(timeline.value[0]).toMatchObject({ kind: 'unsorted', completed: 1, total: 1 });
  expect(JSON.stringify(timeline.value)).not.toContain('secret');
  for (let i = 0; i < 80; i++) noteChange('monitor');
  expect(timeline.value).toHaveLength(64);
  timeline.value = [];
});
