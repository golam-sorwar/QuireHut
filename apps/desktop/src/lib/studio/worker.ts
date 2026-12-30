import { processDocument, type Request } from './engine';
import { lineCounter, type LineChunk } from './lines';

const count = lineCounter();
self.onmessage = ({ data }: MessageEvent<Request | LineChunk>) => {
  self.postMessage('section' in data ? count(data) : processDocument(data));
};
