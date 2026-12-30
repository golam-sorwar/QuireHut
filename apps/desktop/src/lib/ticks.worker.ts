// A worker's timer keeps its pace while the window is hidden. The page's own timers and frames do not.
let timer = setInterval(() => postMessage(0), 33);
onmessage = (event: MessageEvent) => {
  const asked = Math.round(Number(event.data));
  if (!Number.isFinite(asked)) return;
  const fps = Math.max(1, Math.min(60, asked));
  clearInterval(timer);
  timer = setInterval(() => postMessage(0), Math.max(16, Math.round(1000 / fps)));
};
