import { processDocument, type Request } from './engine';
import { documentCounter, lineCounter, type LineChunk } from './lines';

const lines = lineCounter();
const whole = documentCounter();
self.onmessage = ({ data }: MessageEvent<Request | LineChunk>) => {
  self.postMessage('section' in data ? (data.whole ? whole : lines)(data) : processDocument(data));
};
