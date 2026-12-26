import { useCallback, useEffect, useMemo, useState } from 'react';
import { IconRefresh } from '../components/Icons';
import { toastError } from '../components/Toast';
import { gameStats, listInstances } from '../api';
import type { GameStats, GameSession, Instance } from '../types';
import { formatDuration } from './WorldsPage';

function formatDateFull(iso: string | null | undefined): string {
  if (!iso) return '—';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '—';
  return d.toLocaleString('ru-RU', {
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

function sessionDuration(s: GameSession): string {
  if (!s.ended_at) return 'идёт сейчас';
  const start = new Date(s.started_at).getTime();
  const end = new Date(s.ended_at).getTime();
  if (Number.isNaN(start) || Number.isNaN(end)) return '—';
  return formatDuration(Math.max(0, Math.floor((end - start) / 1000)));
}

export default function StatsPage() {
  const [stats, setStats] = useState<GameStats | null>(null);
  const [instances, setInstances] = useState<Map<string, Instance>>(new Map());

  const refresh = useCallback(() => {
    gameStats()
      .then(setStats)
      .catch((err) => toastError(String(err)));
    listInstances()
      .then((list) => setInstances(new Map(list.map((i) => [i.id, i]))))
      .catch(() => {});
  }, []);

  useEffect(refresh, [refresh]);

  const refName = (refId: string, kind?: string) => {
    if (kind === 'engine') return `Engine · ${refId}`;
    return instances.get(refId)?.name ?? refId.slice(0, 8);
  };

  const maxDay = useMemo(
    () => Math.max(1, ...(stats?.by_day.map((d) => d.seconds) ?? [1])),
    [stats],
  );

  const last14 = useMemo(() => {
    const days = stats?.by_day ?? [];
    return days.slice(-14);
  }, [stats]);

  if (stats === null) {
    return (
      <div className="page page--wide">
        <div className="skeleton" style={{ height: '120px', marginBottom: 16 }} />
        <div className="skeleton" style={{ height: '300px' }} />
      </div>
    );
  }

  return (
    <div className="page page--wide">
      <header className="page-header">
        <div>
          <h1>Статистика</h1>
          <p>Время игры и история запусков, записанные лаунчером.</p>
        </div>
        <div className="page-header__actions">
          <button type="button" className="button button--ghost" onClick={refresh}>
            <IconRefresh size={15} /> Обновить
          </button>
        </div>
      </header>

      <div className="stat-cards">
        <div className="stat-card">
          <div className="stat-card__value">{formatDuration(stats.total_play_seconds)}</div>
          <div className="stat-card__label">Всего времени в играх</div>
        </div>
        <div className="stat-card">
          <div className="stat-card__value">{stats.total_sessions}</div>
          <div className="stat-card__label">Сессий</div>
        </div>
        <div className="stat-card">
          <div className="stat-card__value">{stats.running_sessions}</div>
          <div className="stat-card__label">Сейчас запущено</div>
        </div>
        <div className="stat-card">
          <div className="stat-card__value">{formatDateFull(stats.last_session_at)}</div>
          <div className="stat-card__label">Последний запуск</div>
        </div>
      </div>

      {stats.by_day.length > 0 && (
        <section className="panel">
          <h2 className="panel__title">Активность по дням</h2>
          <div className="bar-chart">
            {last14.map((d) => (
              <div key={d.date} className="bar-chart__col" title={`${d.date}: ${formatDuration(d.seconds)}`}>
                <div
                  className="bar-chart__bar"
                  style={{ height: `${Math.max(2, (d.seconds / maxDay) * 100)}%` }}
                />
                <span className="bar-chart__label">{d.date.slice(5)}</span>
              </div>
            ))}
          </div>
        </section>
      )}

      <section className="panel">
        <h2 className="panel__title">По конфигурациям и мирам движка</h2>
        {stats.by_ref.length === 0 ? (
          <div className="muted">Пока нет данных — запустите игру через лаунчер.</div>
        ) : (
          <table className="table">
            <thead>
              <tr>
                <th>Конфигурация / мир</th>
                <th>Сессий</th>
                <th>Время игры</th>
                <th>Последний запуск</th>
              </tr>
            </thead>
            <tbody>
              {stats.by_ref.map((r) => {
                const kind = stats.sessions.find((s) => s.ref_id === r.ref_id)?.kind;
                return (
                  <tr key={`${kind}-${r.ref_id}`}>
                    <td>{refName(r.ref_id, kind)}</td>
                    <td>{r.sessions}</td>
                    <td>{formatDuration(r.play_seconds)}</td>
                    <td>{formatDateFull(r.last_started_at)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </section>

      <section className="panel">
        <h2 className="panel__title">История сессий</h2>
        {stats.sessions.length === 0 ? (
          <div className="muted">Сессий пока не записано.</div>
        ) : (
          <table className="table">
            <thead>
              <tr>
                <th>Начало</th>
                <th>Завершение</th>
                <th>Длительность</th>
                <th>Тип</th>
                <th>Конфигурация / мир</th>
                <th>PID</th>
                <th>Код выхода</th>
              </tr>
            </thead>
            <tbody>
              {stats.sessions.slice(0, 100).map((s) => (
                <tr key={s.id}>
                  <td>{formatDateFull(s.started_at)}</td>
                  <td>{s.ended_at ? formatDateFull(s.ended_at) : '—'}</td>
                  <td>{sessionDuration(s)}</td>
                  <td>{s.kind === 'engine' ? 'Engine' : 'Minecraft'}</td>
                  <td>{refName(s.ref_id, s.kind)}</td>
                  <td className="mono">{s.pid}</td>
                  <td className="mono">{s.exit_code ?? '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {stats.interrupted_sessions > 0 && (
          <div className="muted" style={{ marginTop: 10 }}>
            Прерванных сессий: {stats.interrupted_sessions} — их длительность не учитывается,
            так как момент завершения неизвестен.
          </div>
        )}
      </section>
    </div>
  );
}
