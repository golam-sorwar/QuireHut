const functions = (
  'ABS ADDRESS AND AVERAGE AVERAGEA AVERAGEIF AVERAGEIFS CEILING CHAR CHOOSE CLEAN CODE COLUMN COLUMNS CONCAT CORREL COUNT COUNTA COUNTBLANK COUNTIF COUNTIFS ' +
  'DATE DATEDIF DATEVALUE DAY DAYS EDATE EOMONTH EVEN EXACT EXP FALSE FILTER FIND FLOOR FV GCD HLOOKUP HOUR IF IFERROR IFNA IFS INDEX INDIRECT INT IPMT IRR ' +
  'ISBLANK ISERROR ISEVEN ISNA ISNUMBER ISODD ISOWEEKNUM ISTEXT LARGE LEFT LEN LN LOG LOG10 LOOKUP LOWER MATCH MAX MAXIFS MEDIAN MID MIN MINIFS MINUTE MOD MODE MODE.SNGL MONTH NETWORKDAYS NOT NOW ' +
  'NPER NPV ODD OFFSET OR PERCENTILE PI PMT POWER PPMT PRODUCT PROPER PV QUARTILE RAND RANDBETWEEN RANK RATE REPLACE REPT RIGHT ROUND ROUNDDOWN ROUNDUP ' +
  'ROW ROWS SEARCH SECOND SEQUENCE SIGN SMALL SORT SQRT STDEV SUBSTITUTE SUBTOTAL SUM SUMIF SUMIFS SUMPRODUCT SUMSQ SWITCH TEXT TEXTJOIN TIME TODAY TRANSPOSE TRIM ' +
  'TRUE TRUNC UNIQUE UPPER VALUE VAR VLOOKUP WEEKDAY WEEKNUM WORKDAY XLOOKUP XMATCH XOR YEAR YEARFRAC'
).split(' ');
export function suggestions(value: string): string[] {
  if (!value.startsWith('=') || value.length > 1024) return [];
  const prefix = /(?:^|[=,+*(\/^<>\-&;\s])([A-Za-z]+)$/.exec(value)?.[1]?.toUpperCase();
  if (!prefix || value.split('"').length % 2 === 0 || value.split("'").length % 2 === 0) return [];
  return functions.filter((f) => f.startsWith(prefix)).slice(0, 7);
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
