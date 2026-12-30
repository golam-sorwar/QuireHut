import { shallowRef, ref } from 'vue';
import { featureRequest, native } from './bridge';

export type Feature = 'browser' | 'writing-assistant' | 'sample-guide';
export type Change = 'enable' | 'disable' | 'remove' | 'reinstall' | 'repair' | 'reset';
export interface FeatureStatus {
  browser: 'ready' | 'disabled' | 'unavailable';
  writing: 'setup' | 'ready' | 'disabled';
  guide: 'ready' | 'disabled' | 'removed' | 'repair';
  guideBytes: number;
  guideSourceBytes: number;
  guideText: string | null;
  version: string;
}

export const features = shallowRef<FeatureStatus>();
export const featureError = ref('');
export const changing = ref(false);
// Settings can show the session choice without loading the API editor or any request data.
export const otherServers = ref(false);

export function featureReady(id: string): boolean {
  if (id === 'browser') return features.value?.browser === 'ready';
  if (id === 'writing-assistant') return features.value?.writing === 'ready';
  return true;
}

// The native snapshot is the only authority. Never optimistically enable a route.
export async function refreshFeatures(id?: Feature, action?: Change) {
  if (changing.value) return;
  if (!native) {
    featureError.value = 'Use the desktop application to manage these features.';
    return;
  }
  changing.value = true;
  featureError.value = '';
  try {
    features.value = await featureRequest(id, action);
  } catch (e) {
    if (!action) features.value = undefined;
    featureError.value = typeof e === 'string' ? e : 'Could not read feature settings. Try again.';
  } finally {
    changing.value = false;
  }
}

export async function resetFeatureSettings() {
  return refreshFeatures(undefined, 'reset');
}
