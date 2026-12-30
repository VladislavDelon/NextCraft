/** UI click sound. Plays `sounds/click.*` from the launcher folder when the
 *  backend finds one, otherwise a short synthesised click. */
let context: AudioContext | null = null;
let customBuffer: AudioBuffer | null = null;
// Seconds to skip at the start: downloaded files often begin with silence.
let customOffset = 0;

function ctx(): AudioContext {
  context ??= new AudioContext();
  if (context.state === 'suspended') void context.resume();
  return context;
}

/** Offset of the first audible sample, so the click fires on press, not after a pause. */
function leadingSilence(buffer: AudioBuffer): number {
  const data = buffer.getChannelData(0);
  const limit = Math.min(data.length, Math.floor(buffer.sampleRate));
  for (let i = 0; i < limit; i++) {
    if (Math.abs(data[i]) > 0.005) return i / buffer.sampleRate;
  }
  return 0;
}

/** Loads the custom click once; a bad file leaves the built-in sound on. */
export function setClickSound(dataUrl: string | null) {
  customBuffer = null;
  customOffset = 0;
  if (!dataUrl) return;
  const base64 = dataUrl.slice(dataUrl.indexOf(',') + 1);
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  void ctx()
    .decodeAudioData(bytes.buffer.slice(0))
    .then((buffer) => {
      customBuffer = buffer;
      customOffset = leadingSilence(buffer);
    })
    .catch(() => undefined);
}

function playSynth(ac: AudioContext, now: number) {
  const gain = ac.createGain();
  gain.gain.setValueAtTime(0.0001, now);
  gain.gain.exponentialRampToValueAtTime(0.28, now + 0.002);
  gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.06);
  gain.connect(ac.destination);

  // Low "thud" of the press.
  const tone = ac.createOscillator();
  tone.type = 'triangle';
  tone.frequency.setValueAtTime(340, now);
  tone.frequency.exponentialRampToValueAtTime(120, now + 0.05);
  tone.connect(gain);
  tone.start(now);
  tone.stop(now + 0.07);

  // Short noise "tick" on top.
  const length = Math.floor(ac.sampleRate * 0.025);
  const buffer = ac.createBuffer(1, length, ac.sampleRate);
  const data = buffer.getChannelData(0);
  for (let i = 0; i < length; i++) data[i] = (Math.random() * 2 - 1) * (1 - i / length);
  const noise = ac.createBufferSource();
  noise.buffer = buffer;
  const filter = ac.createBiquadFilter();
  filter.type = 'bandpass';
  filter.frequency.value = 2000;
  noise.connect(filter).connect(gain);
  noise.start(now);
}

function play() {
  const ac = ctx();
  const now = ac.currentTime;
  if (customBuffer) {
    const source = ac.createBufferSource();
    source.buffer = customBuffer;
    const gain = ac.createGain();
    gain.gain.value = 0.9;
    source.connect(gain).connect(ac.destination);
    source.start(now, customOffset);
    return;
  }
  playSynth(ac, now);
}

const CLICKABLE = 'button, a[href], select, label.button, [role="button"], input[type="checkbox"], input[type="radio"]';

function onPress(event: Event) {
  if (document.documentElement.dataset.sound !== 'on') return;
  const target = (event.target as Element | null)?.closest<HTMLElement>(CLICKABLE);
  if (!target || target.matches(':disabled') || target.getAttribute('aria-disabled') === 'true') return;
  // A checkbox inside a clickable tile is pressed by the tile as well.
  if (event.type === 'click' && (event as MouseEvent).detail !== 0) return;
  try {
    play();
  } catch {
    // No audio device: the interface works without the sound.
  }
}

export function installClickSound() {
  // Create/resume the audio context on the very first touch so the first
  // click is instant instead of paying the AudioContext startup cost.
  const warm = () => {
    try {
      ctx();
    } catch {
      /* no audio */
    }
  };
  document.addEventListener('pointerdown', warm, { capture: true, passive: true });
  document.addEventListener('pointerdown', onPress, { capture: true });
  // Keyboard presses (Enter, Space) arrive as clicks without a pointer.
  document.addEventListener('click', onPress, { capture: true });
}
