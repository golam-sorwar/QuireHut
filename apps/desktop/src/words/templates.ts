import { heading, tableBlock } from './layout';
import type { Block } from './review';

const p = (text = '', look: Partial<Block> = {}): Block => ({ text, locked: false, ...look });
const h = (text: string, level = 1) => heading(p(text), level);
const right = (text: string) => p(text, { format: { align: 'right' } });
const dot = (text: string) => p(text, { list: { kind: 'bullet', level: 0 } });
const step = (text: string) => p(text, { list: { kind: 'number', level: 0 } });
const day = () => new Date().toLocaleDateString([], { day: 'numeric', month: 'long', year: 'numeric' });

export interface Template {
  name: string;
  about: string;
  make: () => Block[];
}
/** Ready starts. Words in square brackets are there to be replaced. */
export const templates: readonly Template[] = [
  {
    name: 'Letter',
    about: 'Sender, address, date and greeting',
    make: () => [
      right('[Your name]'),
      right('[Street and number]'),
      right('[Postcode and town]'),
      p(),
      p('[Name of the recipient]'),
      p('[Street and number]'),
      p('[Postcode and town]'),
      p(),
      right(day()),
      p('[Subject]', { format: { bold: true } }),
      p('Dear [name],'),
      p('[Write your letter here.]'),
      p('Yours sincerely,'),
      p(),
      p('[Your name]'),
    ],
  },
  {
    name: 'Report',
    about: 'Title, summary and numbered parts',
    make: () => [
      h('[Title of the report]'),
      p('[Your name] · ' + day(), { format: { color: '5C6675' } }),
      h('Summary', 2),
      p('[The most important result in a few sentences.]'),
      h('Background', 2),
      p('[Why this report was written.]'),
      h('Results', 2),
      p('[What was found.]'),
      tableBlock({
        header: true,
        rows: [
          ['Item', 'Before', 'After'],
          ['', '', ''],
          ['', '', ''],
        ],
      }),
      h('Next steps', 2),
      step('[First step]'),
      step('[Second step]'),
    ],
  },
  {
    name: 'Minutes',
    about: 'People, topics, decisions and tasks',
    make: () => [
      h('Minutes: [meeting]'),
      p('Date: ' + day()),
      p('Present: [names]'),
      p('Apologies: [names]'),
      h('Topics', 2),
      step('[Topic]'),
      step('[Topic]'),
      h('Decisions', 2),
      dot('[Decision]'),
      h('Tasks', 2),
      tableBlock({
        header: true,
        rows: [
          ['Task', 'Who', 'Until'],
          ['', '', ''],
          ['', '', ''],
        ],
      }),
      p('Next meeting: [date and place]'),
    ],
  },
  {
    name: 'CV',
    about: 'Contact, work, education and skills',
    make: () => [
      h('[Your name]'),
      p('[Town] · [telephone] · [email address]', { format: { color: '5C6675' } }),
      h('Profile', 2),
      p('[Who you are and what you are looking for, in two sentences.]'),
      h('Work', 2),
      p('[Job title], [employer]', { format: { bold: true } }),
      p('[From] to [until]'),
      dot('[What you did and what came of it]'),
      h('Education', 2),
      p('[Course], [school]', { format: { bold: true } }),
      p('[From] to [until]'),
      h('Skills', 2),
      dot('[Skill]'),
      dot('[Language and level]'),
    ],
  },
  {
    name: 'Invoice',
    about: 'Items, total and payment details',
    make: () => [
      h('Invoice'),
      p('Invoice number: [number]'),
      p('Date: ' + day()),
      p(),
      p('From: [your name and address]'),
      p('To: [customer name and address]'),
      tableBlock({
        header: true,
        rows: [
          ['Description', 'Quantity', 'Price', 'Amount'],
          ['', '', '', ''],
          ['', '', '', ''],
          ['Total', '', '', ''],
        ],
      }),
      p('Please pay within [14] days.'),
      p('Account: [name, IBAN, reference]'),
    ],
  },
];
