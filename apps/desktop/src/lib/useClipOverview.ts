import { onUnmounted, shallowRef, watch, type Ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from './bridge';
import type { Interval } from './clipTimeline';

/** A track needs at most one waveform. Film requests coalesce while scrolling or playing.
 * Cache only the latest three sets of twelve JPEGs for this source, including the overview. */
export function useClipOverview(
  file: () => OpenedFile,
  visible: Ref<boolean>,
  playing: Ref<boolean>,
  video: Ref<boolean>,
  gif: Ref<boolean>,
) {
  const film = shallowRef<string[]>([]);
  const wave = shallowRef<number[]>([]);
  const region = shallowRef<Interval>([0, 0]);
  const key = () => region.value.join('/');
  const cache = new Map<string, string[]>();
  let generation = 0;
  let readingWave = false;
  let readingFilm = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function frames() {
    const wanted = key();
    if (cache.has(wanted) || readingFilm || !video.value || !visible.value || gif.value || playing.value) return;
    const mine = generation;
    const [start, end] = region.value;
    readingFilm = true;
    try {
      const strip = (await call('lookAtMedia', {
        handle: file().handle,
        ask: { look: 'film', count: 12, start, end },
      })) as string[];
      if (mine !== generation) return;
      if (cache.size >= 3) cache.delete([...cache.keys()].find((k) => k !== '0/0')!);
      cache.set(wanted, strip);
      if (wanted === key()) film.value = strip;
    } catch {
      // The time ruler and native player remain usable without thumbnails.
    } finally {
      if (mine === generation) {
        readingFilm = false;
        if (wanted !== key()) schedule();
      }
    }
  }

  function schedule() {
    clearTimeout(timer);
    film.value = cache.get(key()) ?? [];
    if (!cache.has(key()) && visible.value && !playing.value && video.value && !gif.value) {
      if (key() === '0/0') void frames();
      else timer = setTimeout(frames, 180);
    }
  }

  function read() {
    if (!visible.value || gif.value) return;
    schedule();
    const { handle, info } = file();
    if (readingWave || wave.value.length || info?.type !== 'media' || !info.details.audioTracks) return;
    readingWave = true;
    const mine = generation;
    // The worker samples the overview at 8 kHz. Asking for more buckets than
    // samples would draw trailing silence after very short sound effects.
    const points = Math.max(16, Math.min(4000, Math.floor(info.details.duration * 8000)));
    void call('lookAtMedia', { handle, ask: { look: 'wave', points } })
      .then((peaks) => {
        if (mine === generation) wave.value = peaks as number[];
      })
      .catch(() => undefined)
      .finally(() => {
        if (mine === generation) readingWave = false;
      });
  }
  function forget() {
    generation++;
    clearTimeout(timer);
    cache.clear();
    readingFilm = readingWave = false;
    wave.value = [];
    film.value = [];
    region.value = [0, 0];
  }
  watch(
    [() => file().handle, () => file().revision],
    () => {
      forget();
      read();
    },
    { immediate: true },
  );
  watch(visible, read);
  watch([region, playing], schedule);
  onUnmounted(forget);
  return { film, wave, region };
}
