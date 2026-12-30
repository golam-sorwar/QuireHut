import { shallowRef } from 'vue';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { MASKED_SECRET } from '@/lib/devtools';
import type { Reply } from './checks';
import { coverText } from './cover';
import type { Outcome } from './outcome';

/** What the console keeps of a request. Its headers, its body and the answer are never part of it. */
export interface ConsoleLine {
  id: number;
  at: number;
  method: string;
  address: string;
  /** Nothing while the server has not answered. */
  status?: number;
  outcome?: Outcome;
  elapsed?: number;
  bytes?: number;
  problem: string;
}
/** The oldest line leaves when there are more. */
export const consoleLines = 200;
const longest = 2048;

type Sent = Pick<ApiRequest, 'method' | 'address'> & { query: { name: string; value: string }[] };
/** The address as a copy shows it: a secret keeps its name between braces, and what still looks like one is covered. */
function visible({ address, query }: Sent, secrets: readonly string[]) {
  const [base = ''] = address.split('#');
  const fields = new URLSearchParams(query.map(({ name, value }) => [name, value])).toString();
  const whole = base + (fields ? (base.includes('?') ? '&' : '?') + fields.replace(/%7B%7B(.*?)%7D%7D/g, '{{$1}}') : '');
  const text = coverText(whole, secrets).slice(0, longest);
  const { origin } = URL.canParse(base) ? new URL(base) : { origin: '' };
  if (!origin || text.startsWith(origin)) return text;
  // An address that is hard to read is covered as a whole. The server is still named, unless it is covered itself.
  const server = coverText(origin, secrets);
  return server === origin ? origin + '/' + MASKED_SECRET : server;
}

/** The last requests of an open project. They stay in memory and go with the project. */
export function createConsole() {
  const lines = shallowRef<readonly ConsoleLine[]>([]);
  let last = 0;
  function add(sent: Sent, secrets: readonly string[]) {
    const id = ++last;
    const line = { id, at: Date.now(), method: sent.method, address: visible(sent, secrets), problem: '' };
    lines.value = [...lines.value, line].slice(-consoleLines);
    const change = (part: Partial<ConsoleLine>) =>
      (lines.value = lines.value.map((item) => (item.id === id ? { ...item, ...part } : item)));
    return {
      answered: ({ status, elapsed, bytes }: Reply) => change({ status, elapsed, bytes, outcome: 'answered' }),
      failed: (problem: string, receipt?: Pick<ConsoleLine, 'outcome' | 'status'>) =>
        change({
          problem: coverText(problem, secrets).slice(0, longest),
          ...(receipt ? { ...receipt, elapsed: Math.max(0, Date.now() - line.at) } : {}),
        }),
    };
  }
  return { lines, add, clear: () => (lines.value = []) };
}
