import type { NoteFile } from '@/bindings/NoteFile';
/** What a new note can begin with. A note with the tag "template" is offered beside these. */
export const templates = [
  { name: 'Meeting note', title: 'Meeting', text: '## Agenda\n\n## Decisions\n\n## Actions\n\n- [ ] ' },
  { name: 'Project plan', title: 'Project plan', text: '## Goal\n\n## Steps\n\n- [ ] ' },
  {
    name: 'Shopping list',
    title: 'Shopping',
    text: '## Fruit and vegetables\n\n- [ ] \n\n## Fridge\n\n- [ ] \n\n## Cupboard\n\n- [ ] \n\n## Household\n\n- [ ] ',
  },
  {
    name: 'Lesson',
    title: 'Lesson',
    text: '## Topic\n\n## New words\n\n| Word | Meaning |\n| --- | --- |\n|  |  |\n\n## Questions\n\n## Homework\n\n- [ ] ',
  },
  {
    name: 'Visit',
    title: 'Visit',
    text: '## Who and where\n\n## What to ask\n\n- [ ] \n\n## What was said\n\n## Next steps\n\n- [ ] ',
  },
] as const;
export const own = (notes: readonly NoteFile[]) => notes.filter((n) => n.tags.includes('template')).slice(0, 12);
/** A new note from one that serves as a template: its ticks are open again, and it is no template itself. */
export const fresh = (n: NoteFile) => ({
  title: n.title,
  text: n.text.replace(/^(\s*(?:[-*+]|\d+[.)])\s+)\[[xX]\]/gm, '$1[ ]'),
  tags: n.tags.filter((t) => t !== 'template'),
});
