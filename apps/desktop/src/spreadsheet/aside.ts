import type { drawn } from './highlight';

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
  breaks: [],
  columnBreaks: [],
  area: null,
  titleRows: null,
  titleColumns: null,
});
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
