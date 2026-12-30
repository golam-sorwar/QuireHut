import { processPipeline } from './pipeline';
import type { PipelineStep } from './textTransforms';

self.onmessage = async ({ data }: MessageEvent<{ input: string; steps: PipelineStep[]; key: string }>) => {
  self.postMessage(await processPipeline(data.input, data.steps, data.key));
};
