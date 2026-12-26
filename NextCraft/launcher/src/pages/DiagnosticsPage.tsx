import { useCallback, useEffect, useState } from 'react';
import { toastError } from '../components/Toast';
import * as api from '../api';
import type { GameDiagnostics, InstallState, Instance } from '../types';

export default function DiagnosticsPage() {
  const [instances, setInstances] = useState<Instance[]>([]);
  const [selectedId, setSelectedId] = useState('');
  const [diag, setDiag] = useState<GameDiagnostics | null>(null);
  const [install, setInstall] = useState<InstallState | null>(null);
  const [loading, setLoading] = useState(false);
  const [logTail, setLogTail] = useState(false);

  useEffect(() => {
    api
      .listInstances()
      .then((list) => {
        setInstances(list);
        if (list.length > 0) setSelectedId(list[0].id);
      })
      .catch((err) => toastError(String(err)));
  }, []);

  const refresh = useCallback(() => {
    if (!selectedId) return;
    setLoading(true);
    api
      .gameDiagnostics(selectedId)
      .then(setDiag)
      .catch((err) => toastError(String(err)));
    api
      .installStatusForInstance(selectedId)
      .then(setInstall)
      .catch(() => setInstall(null));
    setLoading(false);
  }, [selectedId]);

  useEffect(refresh, [refresh]);

  const selected = instances.find((i) => i.id === selectedId) ?? null;

  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>Диагностика</h1>
          <p>Состояние игры, логи, crash-отчёты и статус установок по профилям.</p>
        </div>
        <div className="page-header__actions">
          {selected && (
            <>
              <button
                type="button"
                className="button button--ghost"
                onClick={() => api.openGameLog(selected.id).catch((e) => toastError(String(e)))}
              >
                Открыть лог
              </button>
              <button
                type="button"
                className="button button--ghost"
                onClick={() => api.openInstanceFolder(selected.id).catch((e) => toastError(String(e)))}
              >
                Папка профиля
              </button>
              {diag?.latest_crash_report && (
                <button
                  type="button"
                  className="button button--ghost"
                  onClick={() => api.openCrashReport(selected.id).catch((e) => toastError(String(e)))}
                >
                  Crash report
                </button>
              )}
            </>
          )}
        </div>
      </header>

      {instances.length === 0 ? (
        <div className="notice">Профилей пока нет — создайте профиль, чтобы видеть диагностику.</div>
      ) : (
        <>
          <div className="install-actions" style={{ marginBottom: '18px' }}>
            <select
              className="select"
              style={{ maxWidth: '380px' }}
              value={selectedId}
              onChange={(e) => setSelectedId(e.target.value)}
            >
              {instances.map((i) => (
                <option key={i.id} value={i.id}>
                  {i.name} — {i.minecraft_version ?? 'engine'}
                  {i.loader_type ? ` · ${i.loader_type}` : ''}
                </option>
              ))}
            </select>
            <button type="button" className="button button--ghost button--sm" onClick={refresh} disabled={loading}>
              {loading ? 'Обновление…' : 'Обновить'}
            </button>
          </div>

          {selected && (
            <>
              <div className="stat-grid">
                <div className="stat-card">
                  <div className="stat-card__label">Статус игры</div>
                  <div className="stat-card__value">
                    {diag?.running ? (
                      <span className="badge badge--running">Запущена · PID {diag.pid}</span>
                    ) : diag?.state ? (
                      <span className="badge badge--status">{diag.state}</span>
                    ) : (
                      '—'
                    )}
                  </div>
                </div>
                <div className="stat-card">
                  <div className="stat-card__label">Код выхода</div>
                  <div className="stat-card__value mono">{diag?.exit_code ?? '—'}</div>
                </div>
                <div className="stat-card">
                  <div className="stat-card__label">Папка игры</div>
                  <div className="stat-card__value mono" style={{ fontSize: '0.72rem' }}>
                    {diag?.game_dir ?? '—'}
                  </div>
                </div>
                <div className="stat-card">
                  <div className="stat-card__label">Crash-отчёты</div>
                  <div className="stat-card__value">
                    {diag ? diag.crash_reports.length : '—'}
                    {diag?.latest_crash_report && (
                      <div className="mono muted" style={{ fontSize: '0.7rem', marginTop: 4 }}>
                        {diag.latest_crash_report}
                      </div>
                    )}
                  </div>
                </div>
              </div>

              {install && (
                <section className="section-card" style={{ marginBottom: '16px' }}>
                  <header className="section-card__header">
                    <h3>Установка / загрузки</h3>
                    <p>
                      {install.stage} · {install.status}
                      {install.error ? ` · ${install.error}` : ''}
                    </p>
                  </header>
                  <div className="section-card__body">
                    <div className="install-progress">
                      <div className="install-progress__bar">
                        <div
                          className="install-progress__fill"
                          style={{ width: `${Math.max(0, Math.min(100, install.percent))}%` }}
                        />
                      </div>
                      <div className="install-progress__meta mono">
                        <span>{install.current}</span>
                        <span>
                          {install.done}/{install.total} · {Math.round(install.percent)}%
                        </span>
                      </div>
                    </div>
                  </div>
                </section>
              )}

              <section className="section-card">
                <header className="section-card__header">
                  <h3>Хвост лога</h3>
                  <p className="mono" style={{ wordBreak: 'break-all' }}>
                    {diag?.log_path ?? 'лог не найден'}
                  </p>
                </header>
                <div className="section-card__body">
                  {diag && diag.log_tail.length > 0 ? (
                    <>
                      <button
                        type="button"
                        className="button button--ghost button--sm"
                        onClick={() => setLogTail((v) => !v)}
                      >
                        {logTail ? 'Скрыть лог' : `Показать лог (${diag.log_tail.length} строк)`}
                      </button>
                      {logTail && <pre className="log-tail">{diag.log_tail.join('\n')}</pre>}
                    </>
                  ) : (
                    <p className="muted">Лог пуст или игра ещё не запускалась.</p>
                  )}
                </div>
              </section>
            </>
          )}
        </>
      )}
    </div>
  );
}
