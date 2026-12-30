import { musicList, musicRead, type MusicTrack } from './api';
import { loadUiPrefs, UI_PREFS_EVENT } from './uiPrefs';

const MIME: Record<string, string> = {
  mp3: 'audio/mpeg',
  ogg: 'audio/ogg',
  opus: 'audio/ogg',
  wav: 'audio/wav',
  m4a: 'audio/mp4',
  flac: 'audio/flac',
};

const audio = new Audio();
let tracks: MusicTrack[] = [];
let current = '';
let objectUrl = '';
let loading = false;
let failures = 0;
let waitingForGesture = false;
const listeners = new Set<() => void>();

const emit = () => listeners.forEach((fn) => fn());

/** Subscribes to track changes (the settings card shows the playing track). */
export function onMusicChange(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

export function currentTrack(): string {
  return current;
}

export async function refreshTracks(): Promise<MusicTrack[]> {
  try {
    tracks = await musicList();
  } catch {
    tracks = [];
  }
  return tracks;
}

function pickNext(forward: boolean): string {
  if (tracks.length === 0) return '';
  const { musicMode } = loadUiPrefs();
  const index = tracks.findIndex((t) => t.file === current);
  if (musicMode === 'shuffle' && tracks.length > 1) {
    let next = index;
    while (next === index) next = Math.floor(Math.random() * tracks.length);
    return tracks[next].file;
  }
  const step = forward ? 1 : -1;
  return tracks[(index + step + tracks.length) % tracks.length].file;
}

function resumeOnGesture() {
  if (waitingForGesture) return;
  waitingForGesture = true;
  const go = () => {
    waitingForGesture = false;
    if (loadUiPrefs().music) void audio.play().catch(() => undefined);
  };
  window.addEventListener('pointerdown', go, { once: true });
  window.addEventListener('keydown', go, { once: true });
}

async function play(file: string) {
  if (!file || loading) return;
  loading = true;
  try {
    const bytes = await musicRead(file);
    const ext = file.split('.').pop()?.toLowerCase() ?? '';
    const url = URL.createObjectURL(new Blob([bytes], { type: MIME[ext] ?? 'audio/mpeg' }));
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    objectUrl = url;
    current = file;
    audio.src = url;
    failures = 0;
    emit();
    await audio.play().catch(resumeOnGesture);
  } catch {
    failures += 1;
    current = file;
    if (failures < tracks.length) {
      loading = false;
      void play(pickNext(true));
      return;
    }
  } finally {
    loading = false;
  }
}

/** Applies the current preferences: start, stop, volume and the selected track. */
async function sync() {
  const prefs = loadUiPrefs();
  audio.volume = Math.min(1, Math.max(0, prefs.musicVolume / 100));
  if (!prefs.music) {
    audio.pause();
    return;
  }
  if (tracks.length === 0) await refreshTracks();
  if (tracks.length === 0) return;
  const wanted = tracks.some((t) => t.file === prefs.musicTrack) ? prefs.musicTrack : tracks[0].file;
  if (!audio.src || (prefs.musicMode === 'repeat' && wanted !== current)) {
    await play(wanted);
  } else if (audio.paused && !loading) {
    await audio.play().catch(resumeOnGesture);
  }
}

export function nextTrack() {
  void play(pickNext(true));
}

export function previousTrack() {
  void play(pickNext(false));
}

export function initMusic() {
  audio.addEventListener('ended', () => {
    if (loadUiPrefs().musicMode === 'repeat') {
      audio.currentTime = 0;
      void audio.play().catch(resumeOnGesture);
    } else {
      void play(pickNext(true));
    }
  });
  window.addEventListener(UI_PREFS_EVENT, () => void sync());
  void sync();
}
