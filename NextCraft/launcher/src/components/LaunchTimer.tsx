import { useEffect, useReducer } from 'react';
import type { GameStatus } from '../types';

interface Props {
  status: GameStatus | null;
  /** Client-side timestamp (Date.now()) of the Play click — counts the
   *  launcher's own preparation time before the game process spawns. */
  sinceMs?: number | null;
}

/**
 * Плашка-секундомер рядом с кнопкой запуска: живой отсчёт с момента нажатия
 * «Играть» (включая подготовку лаунчера), затем финальное время из лога.
 */
export default function LaunchTimer({ status, sinceMs }: Props) {
  const [, bump] = useReducer((n: number) => n + 1, 0);
  // Живой отсчёт: игра запущена, либо клик по «Играть» ещё не дал процесс
  // (фаза подготовки лаунчера). После выхода процесса без menu_secs — скрыт.
  const live = status?.menu_secs == null && (status?.running === true || (sinceMs != null && status == null));

  useEffect(() => {
    if (!live) return;
    const t = window.setInterval(bump, 1000);
    return () => window.clearInterval(t);
  }, [live]);

  if (!live) return null;

  const fmt = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;

  if (status?.menu_secs != null) {
    return <span className="launch-timer">Меню за {fmt(Math.round(status.menu_secs))}</span>;
  }

  const base = sinceMs ?? (status?.started_at ? Date.parse(status.started_at) : NaN);
  const secs = Number.isFinite(base) ? Math.max(0, Math.floor((Date.now() - base) / 1000)) : 0;
  return (
    <span className="launch-timer launch-timer--live">
      <i />
      Запуск… {fmt(secs)}
    </span>
  );
}
