import { useCallback, useEffect, useRef, useState } from 'react';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';
import { toastError, toastOk } from './Toast';

type State = 'hidden' | 'found' | 'downloading' | 'done';

/** Update check on startup plus a manual one from Settings (a
 * `nextcraft:check-updates` event). Downloads in the background and installs
 * silently; the new version applies on restart. */
export default function UpdateBanner() {
  const [state, setState] = useState<State>('hidden');
  const [version, setVersion] = useState('');
  const [percent, setPercent] = useState(0);
  const update = useRef<Update | null>(null);

  const run = useCallback(async (manual: boolean) => {
    try {
      const found = await check();
      if (!found) {
        if (manual) toastOk('У вас последняя версия лаунчера');
        return;
      }
      update.current = found;
      setVersion(found.version);
      setState('found');
    } catch {
      if (manual) toastError('Не удалось проверить обновления: нет связи с сервером.');
    }
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => void run(false), 5000);
    const manual = () => void run(true);
    window.addEventListener('nextcraft:check-updates', manual);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('nextcraft:check-updates', manual);
    };
  }, [run]);

  if (state === 'hidden') return null;

  const download = async () => {
    const pending = update.current;
    if (!pending) return;
    setState('downloading');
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
  };

  return (
    <div className="update-banner">
      {state === 'found' && (
        <>
          <span>
            Доступна версия <strong>{version}</strong>
          </span>
          <button type="button" className="button button--primary button--sm" onClick={download}>
            Обновить
          </button>
          <button type="button" className="button button--ghost button--sm" onClick={() => setState('hidden')}>
            Позже
          </button>
        </>
      )}
      {state === 'downloading' && (
        <>
          <span>Скачиваем обновление… {percent}%</span>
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
