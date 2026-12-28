/** The functions that can be calculated here: their name, what they take and what they are for. */
const list = `
ABS|number|The size of a number without its sign
ADDRESS|row,column,[kind],[A1 style],[sheet]|The address of a cell as text
AND|condition 1,[condition 2],…|TRUE when every condition is true
AVERAGE|number 1,[number 2],…|The average of numbers
AVERAGEA|value 1,[value 2],…|The average, counting text as 0
AVERAGEIF|cells,condition,[average cells]|The average of the cells that match
AVERAGEIFS|average cells,cells 1,condition 1,…|The average where every condition matches
CEILING|number,step|Rounds up to a multiple of the step
CHAR|number|The character with this number
CHOOSE|position,value 1,[value 2],…|Picks a value by its position
CLEAN|text|Text without control characters
CODE|text|The number of the first character
COLUMN|[cell]|The number of a column
COLUMNS|cells|How many columns there are
CONCAT|text 1,[text 2],…|Joins texts
CORREL|cells 1,cells 2|How closely two lists of numbers go together
COUNT|value 1,[value 2],…|How many cells have a number
COUNTA|value 1,[value 2],…|How many cells are not empty
COUNTBLANK|cells|How many cells are empty
COUNTIF|cells,condition|How many cells match
COUNTIFS|cells 1,condition 1,…|How many rows match every condition
DATE|year,month,day|A date from its parts
DATEDIF|start,end,unit|Time between dates in “Y”, “M” or “D”
DATEVALUE|text|The date that a text stands for
DAY|date|The day of the month
DAYS|end,start|Days between two dates
EDATE|start,months|A date some months later or earlier
EOMONTH|start,months|The last day of a month
EVEN|number|Rounds up to an even number
EXACT|text 1,text 2|Whether two texts are the same, with capitals
EXP|number|e to the power of a number
FALSE||The value FALSE
FILTER|cells,condition,[when empty]|The rows that match
FIND|find,text,[start]|Where a text stands, with capitals
FLOOR|number,step|Rounds down to a multiple of the step
FV|rate,periods,payment,[value now],[type]|What savings are worth in the end
GCD|number 1,[number 2],…|The largest common divisor
HLOOKUP|value,cells,row,[nearest]|Finds a value in the first row and returns from below it
HOUR|time|The hour of a time
IF|condition,when true,[when false]|One value or another
IFERROR|value,when it fails|Another value when a formula fails
IFNA|value,when not found|Another value when nothing is found
IFS|condition 1,value 1,…|The value of the first true condition
INDEX|cells,row,[column]|The cell at a position
INDIRECT|address,[A1 style]|The cell that a text names
INT|number|Rounds down to a whole number
IPMT|rate,period,periods,value now,[value later],[type]|The interest in one payment
IRR|cells,[guess]|The yearly return of payments
ISBLANK|value|Whether a cell is empty
ISERROR|value|Whether a formula fails
ISEVEN|number|Whether a number is even
ISNA|value|Whether nothing was found
ISNUMBER|value|Whether it is a number
ISODD|number|Whether a number is odd
ISOWEEKNUM|date|The week of the year, from Monday
ISTEXT|value|Whether it is text
LARGE|cells,position|The largest, second largest… number
LEFT|text,[count]|The first characters of a text
LEN|text|How many characters a text has
LN|number|The natural logarithm
LOG|number,[base]|The logarithm to a base
LOG10|number|The logarithm to base 10
LOOKUP|value,cells,[result cells]|Finds a value in sorted cells
LOWER|text|Text in small letters
MATCH|value,cells,[kind]|The position of a value. Use 0 for an exact match
MAX|number 1,[number 2],…|The largest number
MAXIFS|max cells,cells 1,condition 1,…|The largest number where every condition matches
MEDIAN|number 1,[number 2],…|The middle number
MID|text,start,count|Characters from the middle of a text
MIN|number 1,[number 2],…|The smallest number
MINIFS|min cells,cells 1,condition 1,…|The smallest number where every condition matches
MINUTE|time|The minute of a time
MOD|number,divisor|What remains after a division
MODE|number 1,[number 2],…|The number that comes most often
MODE.SNGL|number 1,[number 2],…|The number that comes most often
MONTH|date|The month as a number
NETWORKDAYS|start,end,[holidays]|Working days between two dates
NOT|condition|TRUE becomes FALSE and the other way round
NOW||The date and time now
NPER|rate,payment,value now,[value later],[type]|How many payments are needed
NPV|rate,value 1,[value 2],…|What later payments are worth now
ODD|number|Rounds up to an odd number
OFFSET|cell,rows,columns,[height],[width]|Cells some way from another cell
OR|condition 1,[condition 2],…|TRUE when one condition is true
PERCENTILE|cells,share|The number below which this share lies
PI||3.14159…
PMT|rate,periods,value now,[value later],[type]|The regular payment of a loan
POWER|number,power|A number to a power
PPMT|rate,period,periods,value now,[value later],[type]|The repaid part of one payment
PRODUCT|number 1,[number 2],…|Multiplies numbers
PROPER|text|A capital at the start of each word
PV|rate,periods,payment,[value later],[type]|What later payments are worth now
QUARTILE|cells,quarter|The number at a quarter of the list
RAND||A random number from 0 to 1
RANDBETWEEN|lowest,highest|A random whole number
RANK|number,cells,[order]|The place of a number in a list
RATE|periods,payment,value now,[value later],[type],[guess]|The interest of a loan
REPLACE|text,start,count,new text|Puts another text at a position
REPT|text,times|Repeats a text
RIGHT|text,[count]|The last characters of a text
ROUND|number,decimals|Rounds a number
ROUNDDOWN|number,decimals|Rounds towards zero
ROUNDUP|number,decimals|Rounds away from zero
ROW|[cell]|The number of a row
ROWS|cells|How many rows there are
SEARCH|find,text,[start]|Where a text stands, ignoring capitals
SECOND|time|The second of a time
SEQUENCE|rows,[columns],[start],[step]|A list of numbers
SIGN|number|1, 0 or -1
SMALL|cells,position|The smallest, second smallest… number
SORT|cells,[column],[order]|Sorted cells
SQRT|number|The square root
STDEV|number 1,[number 2],…|How far numbers lie from their average
SUBSTITUTE|text,old,new,[which one]|Replaces a text by another one
SUBTOTAL|kind,cells 1,…|A total of the rows in view. 9 is a sum
SUM|number 1,[number 2],…|Adds numbers
SUMIF|cells,condition,[sum cells]|Adds the cells that match
SUMIFS|sum cells,cells 1,condition 1,…|Adds where every condition matches
SUMPRODUCT|cells 1,[cells 2],…|Multiplies row by row and adds
SUMSQ|number 1,[number 2],…|Adds the squares of numbers
SWITCH|value,case 1,result 1,…,[otherwise]|The result of the case that fits
TEXT|value,format|A number as text, such as “0.00”
TEXTJOIN|between,skip empty,text 1,…|Joins texts with something between them
TIME|hour,minute,second|A time from its parts
TODAY||The date today
TRANSPOSE|cells|Turns rows into columns
TRIM|text|Text without extra spaces
TRUE||The value TRUE
TRUNC|number,[decimals]|Cuts decimals off
UNIQUE|cells|Each value once
UPPER|text|Text in capitals
VALUE|text|The number that a text stands for
VAR|number 1,[number 2],…|The variance of numbers
VLOOKUP|value,cells,column,[nearest]|Finds a value in the first column and returns from beside it. End with FALSE for an exact match
WEEKDAY|date,[kind]|The day of the week as a number
WEEKNUM|date,[kind]|The week of the year
WORKDAY|start,days,[holidays]|A date some working days later
XLOOKUP|value,search cells,result cells,[when not found]|Finds a value and returns from beside it
XMATCH|value,cells|The position of a value
XOR|condition 1,[condition 2],…|TRUE when an odd number of conditions is true
YEAR|date|The year of a date
YEARFRAC|start,end,[kind]|The part of a year between two dates
`;
const functions = new Map(
  list
    .trim()
    .split('\n')
    .map((line) => {
      const [name, takes, use] = line.split('|') as [string, string, string];
      return [name, { takes: takes ? takes.split(',') : [], use }] as const;
    }),
);
export interface Help {
  name: string;
  takes: string[];
  use: string;
  /** The part that is being written, counted from zero. */
  at: number;
}
/** What the innermost open function before the cursor takes. */
export function helpFor(value: string): Help | undefined {
  if (!value.startsWith('=') || value.length > 1024) return;
  const open: { name: string; at: number }[] = [];
  for (const [token] of value.matchAll(/"(?:[^"]|"")*(?:"|$)|'(?:[^']|'')*(?:'|$)|[A-Za-z][A-Za-z0-9.]*(?=\()|[(),;{}]/g)) {
    if (/^[A-Za-z]/.test(token)) open.push({ name: token.toUpperCase(), at: -1 });
    else if (token === '(') {
      const last = open.at(-1);
      if (last?.at === -1) last.at = 0;
      else open.push({ name: '', at: 0 });
    } else if (token === '{') open.push({ name: '', at: 0 });
    else if (token === ')' || token === '}') open.pop();
    else if ((token === ',' || token === ';') && open.length) open.at(-1)!.at++;
  }
  const now = open.findLast((o) => o.name && functions.has(o.name));
  if (!now) return;
  const { takes, use } = functions.get(now.name)!;
  // A part that can be repeated stays the last one.
  const last = takes.length - 1;
  return { name: now.name, takes, use, at: takes[last] === '…' ? Math.min(now.at, last) : now.at };
}
const errors: Record<string, string> = {
  '#DIV/0!': 'This formula divides by zero or by an empty cell. Fill that cell, or use IFERROR.',
  '#N/A': 'The value was not found. Check its spelling and spaces, or use IFNA.',
  '#NAME?': 'A function or a name is not known. Check its spelling, and put text in quotation marks.',
  '#REF!': 'This formula uses cells that were deleted. Choose the cells again.',
  '#VALUE!': 'A cell has text where a number is needed. Check the cells in this formula.',
  '#NUM!': 'The result is too large, or a number does not fit this function.',
  '#NULL!': 'Two ranges have no cell in common. Put a comma or a colon between them.',
  '#SPILL!': 'The result needs more cells, and some are not empty. Clear the cells beside or below.',
  '#CALC!': 'The formula has no result, such as a filter without a match.',
};
/** What an error in a cell means and what helps. */
export const explained = (text: string): string | undefined => errors[text.trim().toUpperCase()];
export function suggestions(value: string): string[] {
  if (!value.startsWith('=') || value.length > 1024) return [];
  const prefix = /(?:^|[=,+*(\/^<>\-&;\s])([A-Za-z]+)$/.exec(value)?.[1]?.toUpperCase();
  if (!prefix || value.split('"').length % 2 === 0 || value.split("'").length % 2 === 0) return [];
  return [...functions.keys()].filter((f) => f.startsWith(prefix)).slice(0, 7);
}

type Fragment = { text: string; colour?: number };
export function references(value: string): Fragment[] {
  const parts: Fragment[] = [];
  if (value.length > 1024 || !value.startsWith('=')) return [];
  const seen = new Map<string, number>();
  const matcher =
    /"(?:""|[^"])*(?:"|$)|(?:'(?:''|[^'])+'!|[a-z_]\w*!)?\$?[a-z]{1,3}\$?[1-9]\d*(?::\$?[a-z]{1,3}\$?[1-9]\d*)?(?![\w(])/gi;
  let start = 0;
  for (const match of value.matchAll(matcher)) {
    const text = match[0],
      at = match.index;
    if (text.startsWith('"') || /[\w.]/.test(value[at - 1] ?? '')) continue;
    if (at > start) parts.push({ text: value.slice(start, at) });
    const key = text.replaceAll('$', '').toUpperCase();
    if (!seen.has(key)) seen.set(key, seen.size % 5);
    parts.push({ text, colour: seen.get(key)! });
    start = at + text.length;
  }
  if (start < value.length) parts.push({ text: value.slice(start) });
  return parts;
}
/** The cells of this sheet that a formula names, with the colour of their name. */
export function areasOf(value: string, sheet: string): { area: [number, number, number, number]; colour: number }[] {
  const column = (letters: string) => [...letters.toUpperCase()].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0);
  return references(value).flatMap(({ text, colour }) => {
    const found = /^(?:(?:'((?:''|[^'])+)'|([a-z_]\w*))!)?\$?([a-z]{1,3})\$?(\d+)(?::\$?([a-z]{1,3})\$?(\d+))?$/i.exec(text);
    if (colour === undefined || !found) return [];
    const [, quoted, plain, c1, r1, c2 = c1, r2 = r1] = found;
    const name = quoted?.replaceAll("''", "'") ?? plain;
    if (name && name.toLowerCase() !== sheet.toLowerCase()) return [];
    const rows = [Number(r1), Number(r2)].sort((a, b) => a - b),
      columns = [column(c1!), column(c2!)].sort((a, b) => a - b);
    return [{ area: [rows[0]!, columns[0]!, rows[1]!, columns[1]!], colour }];
  });
}
