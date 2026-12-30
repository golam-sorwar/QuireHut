import { parse, type Branch } from './document';

// Compare decimal orders first, then significant digits. Never expand a large exponent into zeros.
function decimal(text: string) {
  const [mantissa, exponent = '0'] = text.replace(/^-/, '').split(/[eE]/);
  if (exponent.length > 64) throw Error('Use exponents up to 64 characters in numeric filters.');
  const [whole, fraction = ''] = mantissa!.split('.');
  const digits = (whole + fraction).replace(/^0+/, '');
  const sign = !digits ? 0 : text.startsWith('-') ? -1 : 1;
  let end = digits.length;
  while (end && digits[end - 1] === '0') end--;
  return { digits: digits.slice(0, end), sign, order: BigInt(exponent) + BigInt(digits.length - fraction.length) };
}

function compare(left: string, right: ReturnType<typeof decimal>) {
  const a = decimal(left);
  if (a.sign !== right.sign || !a.sign) return a.sign - right.sign;
  if (a.order !== right.order) return a.order < right.order ? -a.sign : a.sign;
  return a.digits === right.digits ? 0 : a.digits < right.digits ? -a.sign : a.sign;
}

export const operators = ['==', '!=', '<', '<=', '>', '>='];

// Use only the indexed source. A property name never becomes a JavaScript property lookup.
export function query(text: string, rows: Branch[], source: string) {
  if (text.length > 2048) throw Error('Use up to 2,048 characters in a JSONPath.');
  if (rows.some((row) => row.duplicate)) throw Error('Resolve repeated keys before running a JSONPath.');
  let remaining = text.trim();
  const invalid = (): never => {
    throw Error(
      'Check the JSONPath near character ' + (text.trim().length - remaining.length + 1) + '. Use a supported step or filter.',
    );
  };
  function take(pattern: RegExp) {
    const part = pattern.exec(remaining)?.[0];
    if (part) remaining = remaining.slice(part.length).trimStart();
    return part;
  }
  function quoted() {
    const raw = take(/^"(?:[^"\\]|\\.)*"|^'(?:[^'\\]|\\.)*'/);
    if (!raw) return invalid();
    // Single-quoted JSONPath names allow escaped apostrophes and unescaped double quotes.
    const encoded = raw.startsWith('"')
      ? raw
      : '"' + raw.slice(1, -1).replace(/\\.|"/g, (s) => (s === "\\'" ? "'" : s === '"' ? '\\"' : s)) + '"';
    try {
      return JSON.parse(encoded) as string;
    } catch {
      return invalid();
    }
  }
  function key() {
    if (take(/^\./)) return take(/^[a-zA-Z_]\w*/) ?? invalid();
    if (!take(/^\[/)) return invalid();
    const name = quoted();
    if (!take(/^\]/)) invalid();
    return name;
  }
  let budget = 300000;
  function children(parent: Branch, visit: (child: Branch) => void) {
    for (let id = parent.id + 1; id <= parent.last; id = rows[id]!.last + 1) {
      if (--budget < 0) throw Error('Too many JSONPath checks. Narrow the query.');
      visit(rows[id]!);
    }
  }
  function filter() {
    const wrapped = take(/^\(/);
    if (!take(/^@/)) invalid();
    const name = remaining.startsWith('.') || remaining.startsWith('[') ? key() : undefined;
    const op = take(/^(?:==|!=|<=|>=|<|>)/) ?? invalid();
    const literal = /^["']/.test(remaining) ? JSON.stringify(quoted()) : (take(/^[^\s\])]+/) ?? invalid());
    if ((wrapped && !take(/^\)/)) || !take(/^\]/)) invalid();
    const expected = parse(literal).root;
    if (expected.kind === 'object' || expected.kind === 'array') invalid();
    const number = expected.kind === 'number' ? decimal(expected.text) : undefined;
    if (!number && op !== '==' && op !== '!=') throw Error('Use numbers for ordered comparisons.');
    return (item: Branch) => {
      let value: Branch | undefined = name === undefined ? item : undefined;
      if (name !== undefined && item.kind === 'object')
        children(item, (child) => {
          if (child.key === name) value = child;
        });
      if (!value || value.kind !== expected.kind) return op === '!=';
      const raw = source.slice(value.start, value.end);
      if (!number) {
        const equal = expected.kind === 'string' ? JSON.parse(raw) === expected.value : raw === literal;
        return op === '==' ? equal : !equal;
      }
      const order = compare(raw, number);
      switch (op) {
        case '==':
          return order === 0;
        case '!=':
          return order !== 0;
        case '<':
          return order < 0;
        case '<=':
          return order <= 0;
        case '>':
          return order > 0;
        default:
          return order >= 0;
      }
    };
  }
  if (!take(/^\$/)) throw Error('Start the JSONPath with $.');
  let hits = rows.slice(0, 1);
  for (let step = 0; remaining; step++) {
    if (step >= 64) throw Error('Use up to 64 JSONPath steps.');
    if (!step && take(/^\.\./)) {
      const name = take(/^[a-zA-Z_]\w*/) ?? invalid();
      hits = rows.filter((row) => row.keyStart >= 0 && row.key === name);
      continue;
    }
    let matches: (item: Branch) => boolean;
    if (take(/^\.\*|^\[\s*\*\s*\]/)) matches = () => true;
    else if (take(/^\[\s*\?/)) matches = filter();
    else if (/^\[\s*[-\d]/.test(remaining)) {
      take(/^\[/);
      const index = Number(take(/^(?:0|-?[1-9]\d*)/) ?? invalid());
      if (!Number.isSafeInteger(index) || !take(/^\]/)) invalid();
      matches = (item) => item.keyStart < 0 && Number(item.key) === (index < 0 ? rows[item.parent]!.count + index : index);
    } else {
      const name = key();
      matches = (item) => item.keyStart >= 0 && item.key === name;
    }
    const next: Branch[] = [];
    for (const parent of hits)
      children(parent, (child) => {
        if (matches(child)) next.push(child);
      });
    hits = next;
  }
  return hits;
}
