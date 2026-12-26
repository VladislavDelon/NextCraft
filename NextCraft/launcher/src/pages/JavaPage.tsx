import { useCallback, useEffect, useRef, useState } from 'react';
import { toastError, toastOk } from '../components/Toast';
import * as api from '../api';
import type { InstallState, JavaInfo } from '../types';

const DETECT_VERSION = '1.21.1';

export default function JavaPage() {
  const [runtimes, setRuntimes] = useState<JavaInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [job, setJob] = useState<InstallState | null>(null);
  const pollRef = useRef<number | null>(null);

  const refresh = useCallback(() => {
    api
      .detectJava(DETECT_VERSION)
      .then(setRuntimes)
      .catch((err) => setError(String(err)));
  }, []);

  useEffect(refresh, [refresh]);

  const jobId = job?.status === 'running' ? job.job_id : null;
  useEffect(() => {
    if (!jobId) return;
    const timer = window.setInterval(() => {
      api
        .installStatus(jobId)
        .then((state) => {
          if (!state) return;
          setJob(state);
          if (state.status === 'done') {
            toastOk('Java runtime установлен.');
            refresh();
          } else if (state.status === 'error') {
            toastError(state.error ?? 'Ошибка установки Java');
          }
        })
        .catch(() => {});
    }, 1000);
    return () => window.clearInterval(timer);
  }, [jobId, refresh]);

  useEffect(() => () => {
    if (pollRef.current !== null) window.clearInterval(pollRef.current);
  }, []);

  const handleInstall = () => {
    setError(null);
    api
      .startJavaInstall()
      .then((id) => api.installStatus(id))
      .then((state) => state && setJob(state))
      .catch((err) => setError(String(err)));
  };

  const handleCancel = () => {
    if (job) api.cancelInstall(job.job_id).catch(() => {});
  };

  const running = job?.status === 'running';
  const compatible = (runtimes ?? []).filter((j) => j.compatible);

  return (
    <div className="page page--narrow">
      <header className="page-header">
        <div>
          <h1>Java Runtime</h1>
          <p>
            Детект и установка Java для Minecraft {DETECT_VERSION} и других версий.
            Собственный runtime хранится в <span className="mono">data/java</span> — системная
            Java и PATH не изменяются.
          </p>
        </div>
      </header>

      {error && <div className="notice notice--error">{error}</div>}

      <section className="section-card">
        <header className="section-card__header">
          <h3>Установленные и найденные runtime</h3>
          <p>
            Совместимых: {compatible.length}
            {runtimes !== null ? ` · всего найдено: ${runtimes.length}` : ''}
          </p>
        </header>
        <div className="section-card__body">
          {runtimes === null && !error && <p className="muted">Поиск Java…</p>}
          {runtimes !== null && runtimes.length === 0 && (
            <p className="muted">Java не найдена. Установите Java 21 кнопкой ниже.</p>
          )}
          {runtimes !== null && runtimes.length > 0 && (
            <div className="java-list">
              {runtimes.map((item) => (
                <div key={item.path} className={`java-item ${item.compatible ? 'java-item--ok' : ''}`}>
                  <span className="mono">{item.path}</span>
                  <span className="muted">
                    {item.version} · spec {item.spec_version}
                    {item.managed ? ' · managed' : ` · ${item.source}`}
                  </span>
                  <span className={`badge ${item.compatible ? 'badge--ok' : 'badge--warn'}`}>
                    {item.compatible ? 'подходит' : 'не подходит'}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      <section className="section-card">
        <header className="section-card__header">
          <h3>Встроенная Java 21</h3>
          <p>Temurin JRE 21 скачивается в data/java без изменения системных настроек.</p>
        </header>
        <div className="section-card__body settings-list">
          {job && job.status === 'running' && (
            <div className="install-progress">
              <div className="install-progress__bar">
                <div
                  className="install-progress__fill install-progress__fill--running"
                  style={{ width: `${Math.max(0, Math.min(100, job.percent))}%` }}
                />
              </div>
              <div className="install-progress__meta mono">
                <span>{job.stage}</span>
                <span>{job.current}</span>
                <span>{Math.round(job.percent)}%</span>
              </div>
            </div>
          )}
          {job && job.status === 'done' && job.result && (
            <p className="notice notice--ok">Java runtime: {job.result}</p>
          )}
          {job && (job.status === 'error' || job.status === 'cancelled') && job.error && (
            <p className="notice notice--error">{job.error}</p>
          )}
          <div className="install-actions">
            <button
              type="button"
              className="button button--primary"
              onClick={handleInstall}
              disabled={running}
            >
              {running ? 'Загрузка Java…' : compatible.length > 0 ? 'Переустановить Java 21' : 'Установить Java 21'}
            </button>
            {running && (
              <button type="button" className="button button--ghost" onClick={handleCancel}>
                Отменить
              </button>
            )}
          </div>
          <p className="muted" style={{ fontSize: '0.78rem' }}>
            Выбор конкретной Java для каждого профиля — на вкладке «Установка» в управлении профилем.
          </p>
        </div>
      </section>
    </div>
  );
}
