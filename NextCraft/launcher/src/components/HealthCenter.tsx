import { useCallback, useEffect, useRef, useState } from 'react';
import * as api from '../api';
import { toastError, toastOk } from './Toast';
import type { CheckItem, HealthReportSummary, HealthStatus } from '../types';

function badge(status: string) {
  const cls =
    status === 'ok'
      ? 'badge--ok'
      : status === 'warn'
        ? 'badge--warn'
        : status === 'error'
          ? 'badge--danger'
          : 'badge--status';
  const labels: Record<string, string> = {
    ok: 'OK',
    warn: 'WARNING',
    error: 'ERROR',
    info: 'INFO',
    skip: 'SKIPPED',
  };
  return <span className={`badge ${cls}`}>{labels[status] ?? status.toUpperCase()}</span>;
}

function ItemRow({ item }: { item: CheckItem }) {
  return (
    <div className="diag-item">
      <div className="diag-item__status">{badge(item.status)}</div>
      <div className="diag-item__body">
        <div className="diag-item__name">
          {item.name}
          {item.code && <span className="mono muted" style={{ marginLeft: 8, fontSize: '0.8125rem' }}>{item.code}</span>}
        </div>
        <div className="diag-item__detail muted">{item.detail}</div>
        {item.recommendation && (
          <div className="diag-item__recommendation">→ {item.recommendation}</div>
        )}
      </div>
    </div>
  );
}

function groupedItems(items: CheckItem[]) {
  const map = new Map<string, CheckItem[]>();
  for (const item of items) {
    const key = item.component || 'other';
    map.set(key, [...(map.get(key) ?? []), item]);
  }
  return [...map.entries()];
}

export default function HealthCenter({ autoStart = 0 }: { autoStart?: number }) {
  const [status, setStatus] = useState<HealthStatus | null>(null);
  const [reports, setReports] = useState<HealthReportSummary[]>([]);
  const [reportDetail, setReportDetail] = useState<Record<string, unknown> | null>(null);
  const [reportFile, setReportFile] = useState('');
  const pollRef = useRef<number | null>(null);

  const refreshReports = useCallback(() => {
    api.listHealthReports().then(setReports).catch(() => setReports([]));
  }, []);

  useEffect(() => {
    api.healthStatus().then(setStatus).catch(() => {});
    refreshReports();
    return () => {
      if (pollRef.current !== null) window.clearInterval(pollRef.current);
    };
  }, [refreshReports]);

  const running = status?.state === 'running';

  const poll = useCallback(() => {
    if (pollRef.current !== null) window.clearInterval(pollRef.current);
    pollRef.current = window.setInterval(() => {
      api
        .healthStatus()
        .then((s) => {
          setStatus(s);
          if (s.state !== 'running') {
            if (pollRef.current !== null) window.clearInterval(pollRef.current);
            pollRef.current = null;
            refreshReports();
            if (s.state === 'done') toastOk('Проверка завершена');
            else if (s.state === 'error') toastError(s.error ?? 'Проверка завершилась с ошибкой');
          }
        })
        .catch(() => {});
    }, 400);
  }, [refreshReports]);

  // Resume polling if a check was started elsewhere (e.g. Home page).
  useEffect(() => {
    api
      .healthStatus()
      .then((s) => {
        setStatus(s);
        if (s.state === 'running') poll();
      })
      .catch(() => {});
  }, [poll]);

  const start = useCallback(async () => {
    try {
      await api.startHealthCheck();
    } catch (err) {
      toastError(String(err));
      return;
    }
    poll();
  }, [poll]);

  // External trigger (page header / Home quick action) bumps autoStart.
  const autoStartRef = useRef(0);
  useEffect(() => {
    if (autoStart !== autoStartRef.current) {
      autoStartRef.current = autoStart;
      if (autoStart > 0) void start();
    }
  }, [autoStart, start]);

  const cancel = async () => {
    try {
      await api.cancelHealthCheck();
    } catch (err) {
      toastError(String(err));
    }
  };

  const openReport = async (file: string) => {
    try {
      const data = await api.getHealthReport(file);
      setReportDetail(data);
      setReportFile(file);
    } catch (err) {
      toastError(String(err));
    }
  };

  const groups = status ? groupedItems(status.items) : [];
  const sortedGroups = [...groups].sort((a, b) => {
    const worst = (items: CheckItem[]) =>
      items.some((i) => i.status === 'error') ? 0 : items.some((i) => i.status === 'warn') ? 1 : 2;
    return worst(a[1]) - worst(b[1]);
  });

  const reportItems: CheckItem[] =
    reportDetail && Array.isArray((reportDetail as { items?: unknown }).items)
      ? ((reportDetail as { items: CheckItem[] }).items)
      : [];

  return (
    <div>
      <div className="install-actions" style={{ marginBottom: 14 }}>
        <button
          type="button"
          className="button button--primary button--lg"
          onClick={start}
          disabled={running}
        >
          {running ? 'Проверка…' : status?.state === 'done' || status?.state === 'cancelled' ? 'Проверить снова' : 'Проверить систему'}
        </button>
        {running && (
          <button type="button" className="button button--ghost" onClick={cancel}>
            Отменить
          </button>
        )}
        {status?.reportPath && (
          <span className="muted mono" style={{ fontSize: '0.875rem', alignSelf: 'center' }}>
            Отчёт: {status.reportPath}
          </span>
        )}
      </div>

      {!status || status.state === 'idle' ? (
        <p className="muted">
          Нажмите «Проверить систему» — NextCraft проверит лаунчер, хранилище,
          Java, Minecraft, загрузчики, Engine, пользователей и миры. Проверки
          безопасны: файлы не изменяются.
        </p>
      ) : (
        <>
          <div className="health-summary">
            <div className="health-summary__progress">
              <div className="install-progress__bar">
                <div
                  className="install-progress__fill"
                  style={{ width: `${status.percent}%` }}
                />
              </div>
              <div className="install-progress__meta mono">
                <span>
                  {running
                    ? `Проверяется: ${status.currentComponent || '…'}`
                    : status.state === 'done'
                      ? 'Проверка завершена'
                      : status.state === 'cancelled'
                        ? 'Проверка отменена'
                        : `Ошибка: ${status.error ?? ''}`}
                </span>
                <span>{status.percent}%</span>
              </div>
            </div>
            <div className="health-summary__counts">
              <span className="badge badge--ok">{status.ok} OK</span>
              <span className="badge badge--warn">{status.warnings} WARNING</span>
              <span className="badge badge--danger">{status.errors} ERROR</span>
              <span className="badge badge--status">{status.skipped} SKIPPED</span>
            </div>
          </div>

          {sortedGroups.map(([component, items]) => (
            <div key={component} className="health-group">
              <div className="health-group__title">{component}</div>
              <div className="diag-report__items">
                {items.map((item, i) => (
                  <ItemRow key={i} item={item} />
                ))}
              </div>
            </div>
          ))}
        </>
      )}

      <h3 style={{ margin: '22px 0 10px', fontSize: '1.0625rem' }}>История проверок</h3>
      {reports.length === 0 ? (
        <p className="muted">Отчётов пока нет — они создаются после каждой полной проверки.</p>
      ) : (
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Дата</th>
                <th>Файл</th>
                <th>OK</th>
                <th>Warn</th>
                <th>Err</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {reports.map((r) => (
                <tr key={r.file}>
                  <td className="mono">{new Date(r.checkedAt).toLocaleString('ru-RU')}</td>
                  <td className="mono muted">{r.file}</td>
                  <td>{r.ok}</td>
                  <td>{r.warnings}</td>
                  <td>{r.errors}</td>
                  <td>
                    <button
                      type="button"
                      className="button button--ghost button--sm"
                      onClick={() => openReport(r.file)}
                    >
                      Открыть
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {reportDetail && (
        <div className="section-card" style={{ marginTop: 14 }}>
          <header className="section-card__header">
            <h3>Отчёт {reportFile}</h3>
            <button
              type="button"
              className="button button--ghost button--sm"
              onClick={() => {
                setReportDetail(null);
                setReportFile('');
              }}
            >
              Закрыть
            </button>
          </header>
          <div className="section-card__body">
            <div className="diag-report__items">
              {reportItems.map((item, i) => (
                <ItemRow key={i} item={item} />
              ))}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
