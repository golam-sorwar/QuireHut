import type { About, Block, Review } from './review';

const none: About = {
  title: '',
  subject: '',
  author: '',
  keywords: '',
  category: '',
  remarks: '',
  changedBy: '',
  company: '',
  manager: '',
  custom: 0,
};
/** What the file says about itself, with the changes made here. */
export const aboutOf = (blocks: readonly Block[], loaded?: Review): About => ({
  ...none,
  ...loaded?.about,
  ...blocks[0]?.about,
});
const personal = ['author', 'changedBy', 'company', 'manager'] as const;
/** The details that name a person or a company. Those of other programs can hold anything. */
export const namesIn = (a: About) => personal.filter((key) => a[key].trim()).length + a.custom;
export const impersonal = (a: About): About => ({ ...a, author: '', changedBy: '', company: '', manager: '', custom: 0 });
export function putAbout(blocks: readonly Block[], about: About): Block[] {
  const next = blocks.slice();
  if (next[0]) next[0] = { ...next[0], about };
  return next;
}
