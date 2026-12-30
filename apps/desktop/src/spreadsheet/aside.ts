import type { Groups } from './groups';
import type { drawn } from './highlight';
import type { FileViews } from './views';

/** The page as it is kept in an Excel workbook. Lengths are in millimetres, rows and columns count from one. */
export interface Page {
  paper: Paper | null;
  landscape: boolean;
  scale: number;
  /** Pages across and down. Zero is as many as needed. */
  fit: [number, number] | null;
  margins: [top: number, right: number, bottom: number, left: number];
  grid: boolean;
  headings: boolean;
  centre: [across: boolean, down: boolean];
  across: boolean;
  first: number | null;
  /** Left, middle and right. Nothing when the file has fonts or pictures there, which stay as they are. */
  header: Texts | null;
  footer: Texts | null;
  /** Whether the first page and the even pages have texts of their own. */
  own: [first: boolean, even: boolean];
  firstHeader: Texts | null;
  firstFooter: Texts | null;
  evenHeader: Texts | null;
  evenFooter: Texts | null;
  /** Where comments are printed. `shown` is where Excel shows them, which is not done here. */
  notes: 'end' | 'shown' | null;
  breaks: number[];
  columnBreaks: number[];
  area: Area | null;
  titleRows: [number, number] | null;
  titleColumns: [number, number] | null;
  /** The file has these in a form that is not shown here. They stay as they are. */
  areaOther?: true;
  titlesOther?: true;
  breaksOther?: true;
}
type Texts = [string, string, string];
/** First row, first column, last row and last column. */
export type Area = [number, number, number, number];
export interface Aside {
  protected: boolean;
  password: boolean;
  page: Page | null;
  names: [name: string, target: string][];
  rules: Area[][];
  checks: Area[][];
  /** The sheet has checks of a newer Excel, which are not shown here. */
  newerChecks?: boolean;
  groups?: Groups;
  tables?: { list: SheetTable[]; looks: TableLook[] };
  /** Formulas are calculated only when a person asks for it. */
  manual?: boolean;
  /** Filter views that are kept in the workbook. */
  views?: FileViews;
}
/** A table of the sheet. Its cells are counted from one, with the headings and the row of totals. */
export interface SheetTable {
  name: string;
  area: Area;
  headings: boolean;
  totals: boolean;
  columns: string[];
  look: string;
  bands: boolean;
  first: boolean;
  last: boolean;
  /** It is filled from somewhere else, such as a database. */
  linked: boolean;
  /** Excel has buttons that filter it. */
  slicers: boolean;
}
/** The colours of a ready-made table, as they are in this workbook. */
export interface TableLook {
  name: string;
  head: Tone;
  bands: [Tone, Tone];
}
export interface Tone {
  fill?: string;
  colour?: string;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  bar?: [share: number, colour: string, bare: boolean];
}
export interface Check {
  kind: string;
  how: string;
  from: string;
  to: string;
  title: string;
  message: string;
  hint: string;
  choices: Choice[] | null;
}
/** A value to choose. Without a kind it is one of the words of a list and is read as if it was typed. */
export interface Choice {
  text: string;
  kind?: string;
  value?: string;
  /** The colour that a rule gives to a cell with this word. */
  fill?: string;
}
export const papers = {
  a4: ['A4', 210, 297],
  a3: ['A3', 297, 420],
  a5: ['A5', 148, 210],
  letter: ['Letter', 215.9, 279.4],
  legal: ['Legal', 215.9, 355.6],
  tabloid: ['Tabloid', 279.4, 431.8],
} as const;
export type Paper = keyof typeof papers;
/** Paper that is usual where this computer is. */
export const homePaper = (language = navigator.language): Paper => (/-(US|CA|MX|PH|CO|CL|VE)\b/.test(language) ? 'letter' : 'a4');
export const plainPage = (): Page => ({
  paper: homePaper(),
  landscape: false,
  scale: 100,
  fit: null,
  margins: [19.1, 17.8, 19.1, 17.8],
  grid: false,
  headings: false,
  centre: [false, false],
  across: false,
  first: null,
  header: ['', '', ''],
  footer: ['', '', ''],
  own: [false, false],
  firstHeader: ['', '', ''],
  firstFooter: ['', '', ''],
  evenHeader: ['', '', ''],
  evenFooter: ['', '', ''],
  notes: null,
  breaks: [],
  columnBreaks: [],
  area: null,
  titleRows: null,
  titleColumns: null,
});
/** Puts the colours of a table under the look of a cell. What was chosen for the cell itself stays. */
export function beneath(design: ReturnType<typeof drawn>, tone: Tone | undefined, own?: string): ReturnType<typeof drawn> {
  if (!tone) return design;
  // Black is what a file says when nobody chose a colour.
  const chosen = own && own !== 'auto' ? true : design.colour && design.colour !== '#000000';
  // The letters of a dark heading belong to its colour. On a colour of the cell they could not be read.
  const letters = design.fill ? design.colour : tone.colour;
  return {
    ...design,
    fill: design.fill ?? tone.fill,
    colour: chosen ? design.colour : letters,
    bold: design.bold || tone.bold,
  };
}
/** Puts the colours of rules over the look of a cell. A bar lies behind its number. */
export function tint(design: ReturnType<typeof drawn>, tone: Tone | undefined): ReturnType<typeof drawn> {
  if (!tone) return design;
  const { bar, underline, strike, ...rest } = tone;
  const lines = design.line?.split(' ') ?? [];
  const keep = (name: string, on: boolean | undefined) => (on ?? lines.includes(name)) && name;
  const line = [keep('underline', underline), keep('line-through', strike)].filter(Boolean).join(' ');
  const next = { ...design, ...rest, line: line || undefined };
  if (!bar) return next;
  const [share, colour, bare] = bar;
  const add = (list: string | undefined, value: string) => (list ? list + ', ' + value : value);
  const { backgroundImage, backgroundSize, backgroundPosition } = design.images as Record<string, string | undefined>;
  next.images = {
    backgroundImage: add(backgroundImage, `linear-gradient(${colour}99, ${colour}99)`),
    backgroundSize: add(backgroundSize, `${Math.round(share * 1000) / 10}% 100%`),
    backgroundPosition: add(backgroundPosition, '0 0'),
    backgroundRepeat: 'no-repeat',
  };
  if (bare) next.colour = 'transparent';
  return next;
}
