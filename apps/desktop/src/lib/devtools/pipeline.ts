import { BASE64_MAX_INPUT_BYTES as limit } from './base64';
import { runPipeline, utf8Bytes, type PipelineRunResult, type PipelineStep } from './textTransforms';

type Data = string | Uint8Array<ArrayBuffer>;
const encoder = new TextEncoder();
const size = (data: Data) => (typeof data === 'string' ? utf8Bytes(data) : data.byteLength);
const tooLarge = 'Each step is limited to 2 MiB. Use less input.';
const hexPairs = Array.from({ length: 256 }, (_, byte) => byte.toString(16).padStart(2, '0'));

function hex(bytes: Uint8Array) {
  let out = '';
  for (let i = 0; i < bytes.length; i += 4096) {
    out += Array.from(bytes.subarray(i, i + 4096), (byte) => hexPairs[byte]).join('');
  }
  return out;
}

async function compress(bytes: Uint8Array<ArrayBuffer>, format: 'gzip' | 'deflate', expand: boolean) {
  if (typeof CompressionStream === 'undefined' || typeof DecompressionStream === 'undefined') {
    throw new Error('Compression is unavailable on this system.');
  }
  // Small input chunks bound how much the decompressor can expand in one turn.
  let offset = 0;
  const source = new ReadableStream<Uint8Array<ArrayBuffer>>({
    pull(controller) {
      if (offset >= bytes.length) controller.close();
      else {
        controller.enqueue(bytes.subarray(offset, offset + 4096));
        offset += 4096;
      }
    },
  });
  const transform = expand ? new DecompressionStream(format) : new CompressionStream(format);
  const reader = source.pipeThrough(transform).getReader();
  const output = new Uint8Array(limit);
  let length = 0;
  for (;;) {
    const chunk = await reader.read().catch(() => {
      throw new Error('Check the compressed data and format.');
    });
    if (chunk.done) return output.slice(0, length);
    if (length + chunk.value.length > limit) {
      await reader.cancel().catch(() => {});
      throw new Error(tooLarge);
    }
    output.set(chunk.value, length);
    length += chunk.value.length;
  }
}

async function transform(data: Data, step: PipelineStep, key: string, warnings: string[]): Promise<Data> {
  const bytes = typeof data === 'string' ? encoder.encode(data) : data;
  switch (step.kind) {
    case 'hex-encode':
      if (bytes.length > limit / 2) throw new Error(tooLarge);
      return hex(bytes);
    case 'hex-decode': {
      if (typeof data !== 'string') throw new Error('Expected hexadecimal text.');
      const digits = data.replace(/\s/g, '');
      if (digits.length % 2 || /[^0-9a-f]/i.test(digits)) throw new Error('Enter pairs of hex digits.');
      return Uint8Array.from({ length: digits.length / 2 }, (_, i) => parseInt(digits.slice(i * 2, i * 2 + 2), 16));
    }
    case 'utf8-decode':
      try {
        return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
      } catch {
        throw new Error('These bytes are not valid UTF-8.');
      }
    case 'gzip':
    case 'gunzip':
    case 'deflate':
    case 'inflate':
      return compress(
        bytes,
        step.kind === 'gzip' || step.kind === 'gunzip' ? 'gzip' : 'deflate',
        step.kind === 'gunzip' || step.kind === 'inflate',
      );
    case 'sha256':
    case 'sha512':
    case 'hmac-sha256': {
      if (!globalThis.crypto?.subtle) throw new Error('Secure hashing is unavailable on this system.');
      if (step.kind !== 'hmac-sha256')
        return new Uint8Array(await crypto.subtle.digest(step.kind === 'sha256' ? 'SHA-256' : 'SHA-512', bytes));
      if (!key || key.length > 4096) throw new Error('Enter a key of 1 to 4,096 characters.');
      const secret = await crypto.subtle.importKey('raw', encoder.encode(key), { name: 'HMAC', hash: 'SHA-256' }, false, [
        'sign',
      ]);
      return new Uint8Array(await crypto.subtle.sign('HMAC', secret, bytes));
    }
    default: {
      if (typeof data !== 'string') throw new Error('Add Bytes to UTF-8 or Hex encode before this text step.');
      const text = runPipeline(data, [step]);
      const run = text.steps[0]!;
      if (!run.ok) throw new Error(run.error ?? 'The text step failed.');
      warnings.push(...run.warnings);
      return text.output;
    }
  }
}

export async function processPipeline(input: string, steps: readonly PipelineStep[], key = ''): Promise<PipelineRunResult> {
  const result: PipelineRunResult = {
    ok: true,
    output: '',
    failedStepIndex: null,
    failedStepLabel: null,
    error: null,
    warnings: [],
    steps: [],
  };
  if (steps.length > 32 || input.length > limit || size(input) > limit) {
    return { ...result, ok: false, error: steps.length > 32 ? 'Choose at most 32 steps.' : tooLarge };
  }
  let current: Data = input;
  for (const [i, step] of steps.entries()) {
    const inputBytes = size(current);
    const warnings: string[] = [];
    const run = { stepId: step.id, label: step.label, enabled: step.enabled, inputBytes, warnings };
    try {
      if (step.enabled) current = await transform(current, step, key, warnings);
      const outputBytes = size(current);
      if (outputBytes > limit) throw new Error(tooLarge);
      result.warnings.push(...warnings);
      const preview = typeof current === 'string' ? current.slice(0, 200) : hex(current.subarray(0, 100));
      result.steps.push({ ...run, ok: true, outputBytes, preview, binary: typeof current !== 'string', error: null });
    } catch (e) {
      const reason = e instanceof Error ? e.message : 'The step failed.';
      result.steps.push({ ...run, ok: false, outputBytes: 0, preview: '', error: reason });
      return {
        ...result,
        ok: false,
        failedStepIndex: i,
        failedStepLabel: step.label,
        error: `Step ${i + 1} (${step.label}): ${reason}`,
      };
    }
  }
  if (typeof current !== 'string') result.warnings.push('Binary result. Preview, Copy and Save use hex text.');
  result.output = typeof current === 'string' ? current : hex(current);
  return result;
}
