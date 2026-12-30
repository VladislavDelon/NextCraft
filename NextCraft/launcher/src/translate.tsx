/** Russian versions of catalog descriptions, translated by Google and cached. */
import { useSyncExternalStore } from 'react';

const KEY = 'nextcraft.ru';
const URL_RU = 'https://clients5.google.com/translate_a/t?client=dict-chrome-ex&sl=en&tl=ru';
const BATCH = 20;

function load(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? '{}');
  } catch {
    return {};
  }
}

let cache = load();
const requested = new Set<string>();
let queue: string[] = [];
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

async function translate(texts: string[]) {
  try {
    const body = new URLSearchParams(texts.map((text) => ['q', text]));
    const response = await fetch(URL_RU, { method: 'POST', body });
    if (!response.ok) return;
    const result: string[] = await response.json();
    if (Object.keys(cache).length > 2000) cache = {};
    texts.forEach((text, i) => {
      if (result[i]) cache[text] = result[i];
    });
    localStorage.setItem(KEY, JSON.stringify(cache));
    listeners.forEach((listener) => listener());
  } catch {
    // Offline: the original text stays on screen.
  }
}

function flush() {
  const texts = queue;
  queue = [];
  for (let i = 0; i < texts.length; i += BATCH) translate(texts.slice(i, i + BATCH));
}

function request(text: string) {
  if (!text || cache[text] || requested.has(text) || /[а-яё]/i.test(text)) return;
  requested.add(text);
  if (queue.push(text) === 1) window.setTimeout(flush, 50);
}

/** Renders the Russian text, or the original until the translation arrives. */
export default function Ru({ text }: { text: string | null | undefined }) {
  const source = text ?? '';
  const russian = useSyncExternalStore(subscribe, () => cache[source] ?? source);
  request(source);
  return <>{russian}</>;
}
