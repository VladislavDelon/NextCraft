import { useEffect, useState } from 'react';

export type ToastKind = 'ok' | 'error' | 'info';

interface ToastItem {
  id: number;
  kind: ToastKind;
  text: string;
}

type Listener = (items: ToastItem[]) => void;

let items: ToastItem[] = [];
let history: ToastItem[] = [];
let nextId = 1;
const listeners = new Set<Listener>();

function emit() {
  listeners.forEach((listener) => listener(items));
}

function push(kind: ToastKind, text: string) {
  const id = nextId++;
  items = [...items, { id, kind, text }];
  history = [{ id, kind, text }, ...history].slice(0, 10);
  emit();
  window.setTimeout(() => dismiss(id), kind === 'error' ? 7000 : 4000);
}

export function toastOk(text: string) {
  push('ok', text);
}
export function toastError(text: string) {
  push('error', text);
}
export function toastInfo(text: string) {
  push('info', text);
}

function dismiss(id: number) {
  items = items.filter((item) => item.id !== id);
  emit();
}

/** Last notifications of this session, newest first. */
export function useToastHistory(): ToastItem[] {
  const [list, setList] = useState(history);
  useEffect(() => {
    const listener: Listener = () => setList(history);
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);
  return list;
}

const ICONS: Record<ToastKind, string> = { ok: '✓', error: '✕', info: 'i' };

export function ToastHost() {
  const [list, setList] = useState<ToastItem[]>(items);

  useEffect(() => {
    const listener: Listener = setList;
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);

  if (list.length === 0) return null;
  return (
    <div className="toast-stack" role="status" aria-live="polite">
      {list.map((item) => (
        <div key={item.id} className={`toast toast--${item.kind}`}>
          <span className="toast__icon">{ICONS[item.kind]}</span>
          <div className="toast__body">{item.text}</div>
          <button
            type="button"
            className="toast__close"
            aria-label="Закрыть"
            onClick={() => dismiss(item.id)}
          >
            ×
          </button>
        </div>
      ))}
    </div>
  );
}
