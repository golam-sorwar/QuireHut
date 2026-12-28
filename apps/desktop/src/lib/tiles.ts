/** Loads document tiles through one short queue so scrolling never floods the worker. */
import { draw, type Pixels } from './bridge';

export const TILE = 512;
interface Consumer {
  wanted: () => boolean;
  priority: () => number;
  resolve: (picture: HTMLCanvasElement | null) => void;
  reject: (error: unknown) => void;
}
interface Request {
  ask: TileAsk;
  consumers: Consumer[];
  running: boolean;
}
const requests = new Map<string, Request>();
let busy = 0;
const cache = new Map<string, HTMLCanvasElement>();
let bytes = 0;
const budget = 64 * 1024 * 1024;
const cost = (c: HTMLCanvasElement) => c.width * c.height * 4;
function evict(key: string) {
  const c = cache.get(key);
  if (c) bytes -= cost(c);
  cache.delete(key);
}

function drop(key: string, job: Request) {
  requests.delete(key);
  for (const c of job.consumers) c.resolve(null);
  job.consumers = [];
}

/** Drop obsolete consumers before dispatch. One thumbnail can also serve as a reader preview. */
export function pruneTiles() {
  for (const [key, job] of requests) {
    job.consumers = job.consumers.filter((c) => {
      if (c.wanted()) return true;
      c.resolve(null);
      return false;
    });
    if (!job.consumers.length && !job.running) requests.delete(key);
  }
}

async function render(key: string, job: Request) {
  const { session, page, scale, x, y, w, h, draft, before } = job.ask;
  try {
    const pixels = await draw('tile', { session, page, scale, x, y, w, h, draft: !!draft, before: !!before });
    // The synchronous native draw can finish after a close, edit or direction change.
    if (!job.consumers.some((c) => c.wanted())) {
      if (requests.get(key) === job) drop(key, job);
      return;
    }
    const picture = paint(pixels);
    if (!draft) {
      cache.set(key, picture);
      bytes += cost(picture);
      while (cache.size > 96 || bytes > budget) {
        const first = cache.keys().next().value;
        if (first === undefined) break;
        evict(first);
      }
    }
    for (const c of job.consumers) c.resolve(c.wanted() ? picture : null);
  } catch (e) {
    for (const c of job.consumers) {
      if (c.wanted()) c.reject(e);
      else c.resolve(null);
    }
  } finally {
    if (requests.get(key) === job) requests.delete(key);
    busy--;
    pump();
  }
}

function pump() {
  if (busy >= 2 || !requests.size) return;
  pruneTiles();
  // Re-evaluate visibility when a slot opens. Reserve one slot for visible work.
  let best = -Infinity,
    next: [string, Request] | undefined;
  for (const pair of requests) {
    const job = pair[1];
    if (job.running) continue;
    for (const c of job.consumers) {
      const score = c.priority();
      if (score > best) {
        best = score;
        next = pair;
      }
    }
  }
  if (!next || (best < 0 && busy)) return;
  next[1].running = true;
  busy++;
  void render(...next);
}
export function paint(p: Pixels): HTMLCanvasElement {
  const c = document.createElement('canvas');
  c.width = p.width;
  c.height = p.height;
  c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
  return c;
}
export interface TileAsk {
  session: string;
  version: number;
  /** Counts the states of a paragraph being typed; zero for the document itself. */
  draft?: number;
  /** The page as it was when the document was opened. */
  before?: boolean;
  page: number;
  scale: number;
  x: number;
  y: number;
  w: number;
  h: number;
}
/** Resolves with null when the tile is no longer wanted. */
export function tile(t: TileAsk, wanted: () => boolean, priority: () => number = () => 0): Promise<HTMLCanvasElement | null> {
  const key = [t.session, t.version, t.draft ?? 0, +!!t.before, t.page, t.scale, t.x, t.y, t.w, t.h].join();
  if (!wanted()) return Promise.resolve(null);
  const hit = cache.get(key);
  if (hit) {
    cache.delete(key);
    cache.set(key, hit);
    return Promise.resolve(hit);
  }
  return new Promise((resolve, reject) => {
    let job = requests.get(key);
    if (!job) {
      job = { ask: t, consumers: [], running: false };
      requests.set(key, job);
    }
    job.consumers.push({ wanted, priority, resolve, reject });
    pump();
  });
}
/** Frees pictures of a closed or edited document, including pending replies. */
export function forget(session: string, keep = -1): void {
  const stale = (k: string) => k.startsWith(`${session},`) && !k.startsWith(`${session},${keep},`);
  for (const k of cache.keys()) if (stale(k)) evict(k);
  for (const [k, job] of requests) if (stale(k)) drop(k, job);
}
export function forgetAll(): void {
  // A manual cache clear must not cancel draws still needed on screen.
  pruneTiles();
  cache.clear();
  bytes = 0;
}
