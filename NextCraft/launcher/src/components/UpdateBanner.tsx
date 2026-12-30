import { useCallback, useEffect, useRef, useState } from 'react';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';
import { toastError, toastOk } from './Toast';

type State = 'hidden' | 'found' | 'downloading' | 'done';

/** Checks on startup, when the network comes back and every 30 minutes, plus
 * a manual check from Settings (a `nextcraft:check-updates` event). A found
 * update is downloaded and installed automatically; it applies on restart. */
export default function UpdateBanner() {
  const [state, setState] = useState<State>('hidden');
  const [version, setVersion] = useState('');
  const [percent, setPercent] = useState(0);
  const update = useRef<Update | null>(null);

  const busy = useRef(false);

  const install = useCallback(async (pending: Update) => {
    setState('downloading');
    setPercent(0);
    let total = 0;
    let loaded = 0;
    try {
      await pending.downloadAndInstall((event) => {
        if (event.event === 'Started') {
          total = event.data.contentLength ?? 0;
        } else if (event.event === 'Progress') {
          loaded += event.data.chunkLength;
          if (total) setPercent(Math.min(100, Math.round((loaded / total) * 100)));
        }
      });
      setState('done');
    } catch (err) {
      toastError(`Не удалось скачать обновление: ${String(err)}`);
      setState('found');
    }
  }, []);

  const run = useCallback(async (manual: boolean) => {
    if (busy.current) return;
    busy.current = true;
    try {
      const found = await check();
      if (!found) {
        if (manual) toastOk('У вас последняя версия лаунчера');
        return;
      }
      update.current = found;
      setVersion(found.version);
      await install(found);
    } catch {
      if (manual) toastError('Не удалось проверить обновления: нет связи с сервером.');
    } finally {
      busy.current = false;
    }
  }, [install]);

  useEffect(() => {
    const timer = window.setTimeout(() => void run(false), 5000);
    const manual = () => void run(true);
    const auto = () => void run(false);
    const interval = window.setInterval(auto, 30 * 60 * 1000);
    window.addEventListener('nextcraft:check-updates', manual);
    window.addEventListener('online', auto);
    return () => {
      window.clearTimeout(timer);
      window.clearInterval(interval);
      window.removeEventListener('nextcraft:check-updates', manual);
      window.removeEventListener('online', auto);
    };
  }, [run]);

  if (state === 'hidden') return null;

  return (
    <div className="update-banner">
      {state === 'found' && (
        <>
          <span>
            Не удалось установить версию <strong>{version}</strong>
          </span>
          <button type="button" className="button button--primary button--sm" onClick={() => update.current && void install(update.current)}>
            Повторить
          </button>
          <button type="button" className="button button--ghost button--sm" onClick={() => setState('hidden')}>
            Позже
          </button>
        </>
      )}
      {state === 'downloading' && (
        <>
          <span>Скачиваем обновление {version}… {percent}%</span>
          <span className="update-banner__bar">
            <span style={{ width: `${percent}%` }} />
          </span>
        </>
      )}
      {state === 'done' && (
        <>
          <span>Обновление установлено. Применится при перезапуске.</span>
          <button type="button" className="button button--primary button--sm" onClick={() => void relaunch()}>
            Перезапустить
          </button>
        </>
      )}
    </div>
  );
}

/** Fired by the settings button. */
export function checkForUpdatesManually() {
  window.dispatchEvent(new Event('nextcraft:check-updates'));
}
