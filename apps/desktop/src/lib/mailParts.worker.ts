import { mailParts } from './mailParts';

self.onmessage = ({ data }: MessageEvent<string>) => {
  try {
    self.postMessage(mailParts(data));
  } catch {
    self.postMessage(null);
  }
};
