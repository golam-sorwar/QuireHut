import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';

export const note: NoteFile = {
  id: 'n1',
  title: 'Next meeting',
  tags: ['work'],
  pinned: false,
  links: [],
  text: 'Bring the forms.',
  revision: 'r1',
  modified: 1798329600000,
};

export const reminder: Reminder = {
  id: 'r1',
  title: 'Bring forms',
  date: '2027-01-31',
  time: null,
  zone: 'Europe/Dublin',
  repeat: 'monthly',
  note: 'n1',
  state: 'waiting',
  laterUntil: null,
  shown: [],
};
