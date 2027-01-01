import { ref, shallowRef, watch, onBeforeUnmount } from 'vue';
import { invokeDevTool } from '../devtools';
import { AppError, asError } from '../bridge';
import { explain } from '../format';
import { empty, processDocument, type Request, type Result, type Mode } from './engine';
import { defaults, format, parse, bytes, limit } from './document';

export function session(code: boolean) {
  const source = ref(''),
    secondary = ref(''),
    mode = ref<Mode>(code ? 'Generate Code' : 'Format'),
    options = ref({ ...defaults });
  const result = shallowRef(empty()),
    busy = ref(false),
    live = ref(true),
    stale = ref(false);
  let revision = 0,
    worker: Worker | undefined,
    timer: ReturnType<typeof setTimeout> | undefined,
    /** The conversion that a separate process works on. */
    task = '';
  function cancel() {
    ++revision;
    if (task) void invokeDevTool('devtools.cancel', { task }).catch(() => {});
    task = '';
    worker?.terminate();
    worker = undefined;
    clearTimeout(timer);
    timer = undefined;
    busy.value = false;
  }
  function run(manual = false) {
    cancel();
    const id = revision;
    const text = source.value;
    result.value = empty();
    stale.value = !manual && !live.value && !!text;
    if (stale.value || !text) return;
    if (
      text.length > limit ||
      bytes(text) > limit ||
      (mode.value === 'Compare' && (secondary.value.length > limit || bytes(secondary.value) > limit))
    ) {
      result.value = { ...empty(), error: 'Choose up to 2 MiB of UTF-8 text.' };
      return;
    }
    const request: Request = {
      source: text,
      secondary: mode.value === 'Compare' ? secondary.value : '',
      mode: mode.value,
      options: { ...options.value, schema: mode.value === 'Format' ? options.value.schema : '' },
    };
    const o = request.options;
    const offload =
      text.length + request.secondary.length + o.schema.length >= 4096 || request.mode === 'Convert' || request.mode === 'Table';
    const isCurrent = () =>
      id === revision &&
      source.value === text &&
      mode.value === request.mode &&
      (request.mode !== 'Compare' || secondary.value === request.secondary);
    busy.value = true;
    function finish(r: Result) {
      if (!isCurrent()) return;
      if (bytes(r.output) > limit * 4) r = { ...empty(), error: 'The output exceeds 8 MiB.' };
      result.value = r;
      cancel();
    }
    async function receive(r: Result) {
      if (!isCurrent()) return;
      if (!r.nativeConversion) return finish(r);
      const own = (task = crypto.randomUUID());
      try {
        const conversion = await invokeDevTool<{ output: string; warnings: { detail: string }[] }>('devtools.convert', {
          text,
          from: o.from,
          to: o.to,
          root: o.root,
          task: own,
        });
        if (!isCurrent()) return;
        r.output =
          o.to === 'json'
            ? format(parse(conversion.output), { ...defaults, indent: o.indent, eol: o.eol, newline: o.newline })
            : conversion.output;
        r.issues.push(...conversion.warnings.slice(0, 20).map((w) => w.detail));
        r.issues.push(
          o.from === 'xml' || o.to === 'xml'
            ? 'Simple XML only. Root name and comments are omitted on import. Repeated tags become arrays. Key order may change.'
            : 'Number spelling is preserved. Other readers may round numbers. Check dates, types and key order.',
        );
      } catch (e) {
        if (!isCurrent()) return;
        r.output = '';
        r.error = e instanceof Error && !(e instanceof AppError) ? e.message : explain(asError(e)).title;
      }
      // It has ended, so there is nothing left to stop.
      task = '';
      finish(r);
    }
    function compute() {
      if (!isCurrent()) return;
      timer = undefined;
      if (typeof Worker === 'undefined' || !offload) return void receive(processDocument(request));
      try {
        const current = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
        worker = current;
        current.onmessage = (event: MessageEvent<Result>) => {
          if (!isCurrent()) return;
          current.onmessage = null;
          current.onerror = null;
          current.terminate();
          if (worker === current) worker = undefined;
          void receive(event.data);
        };
        current.onerror = () => {
          if (!isCurrent()) return;
          current.onmessage = null;
          current.onerror = null;
          current.terminate();
          if (worker === current) worker = undefined;
          finish({ ...empty(), error: 'Processing stopped. Try a smaller document.' });
        };
        current.postMessage(request);
      } catch {
        finish({ ...empty(), error: 'Could not start the local processor.' });
      }
    }
    if (!manual && offload) timer = setTimeout(compute, 220);
    else compute();
  }
  watch([source, secondary, mode, options, live], () => run(), { deep: true });
  onBeforeUnmount(cancel);
  return { source, secondary, mode, options, result, busy, live, stale, run, cancel };
}
