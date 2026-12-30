import { useCallback, useEffect, useMemo, useState } from 'react';
import { toastError, toastOk } from '../components/Toast';
import HealthCenter from '../components/HealthCenter';
import LogsPanel from '../components/LogsPanel';
import * as api from '../api';
import type {
  DiagnosticsReport,
  GameDiagnostics,
  InstallState,
  Instance,
  InstalledMod,
  VerifyReport,
  WorldInfo,
} from '../types';

// ---------------------------------------------------------------------------
// Small report renderer
// ---------------------------------------------------------------------------

const STATUS_LABELS: Record<string, string> = {
  ok: 'OK',
  warn: 'Предупреждение',
  error: 'Ошибка',
  info: 'Инфо',
  skip: 'Пропущено',
};

function statusBadge(status: string) {
  const cls =
    status === 'ok'
      ? 'badge--ok'
      : status === 'warn'
        ? 'badge--warn'
        : status === 'error'
          ? 'badge--danger'
          : 'badge--status';
  return <span className={`badge ${cls}`}>{STATUS_LABELS[status] ?? status}</span>;
}

function ReportView({ report }: { report: DiagnosticsReport }) {
  return (
    <div className="diag-report">
      <div className="diag-report__summary">
        <span className="badge badge--ok">{report.ok} успешно</span>
        <span className="badge badge--warn">{report.warnings} предупреждений</span>
        <span className="badge badge--danger">{report.errors} ошибок</span>
        <span className="muted">
          Проверено: {new Date(report.checkedAt).toLocaleString('ru-RU')}
        </span>
      </div>
      <div className="diag-report__items">
        {report.items.map((item, i) => (
          <div key={i} className="diag-item">
            <div className="diag-item__status">{statusBadge(item.status)}</div>
            <div className="diag-item__name">{item.name}</div>
            <div className="diag-item__detail muted">{item.detail}</div>
          </div>
        ))}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

type DiagTab = 'health' | 'logs' | 'checks';

export default function DiagnosticsPage() {
  const [tab, setTab] = useState<DiagTab>('health');
  const [healthAutoStart, setHealthAutoStart] = useState(0);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [instanceId, setInstanceId] = useState('');
  const [worlds, setWorlds] = useState<WorldInfo[]>([]);
  const [worldKey, setWorldKey] = useState(''); // "instanceId/world"

  const [verify, setVerify] = useState<VerifyReport | null>(null);
  const [verifyRunning, setVerifyRunning] = useState(false);
  const [diag, setDiag] = useState<GameDiagnostics | null>(null);
  const [install, setInstall] = useState<InstallState | null>(null);
  const [mods, setMods] = useState<InstalledMod[] | null>(null);
  const [logTail, setLogTail] = useState(false);

  const [worldReport, setWorldReport] = useState<DiagnosticsReport | null>(null);
  const [worldRunning, setWorldRunning] = useState(false);

  useEffect(() => {
    api
      .listInstances()
      .then((list) => {
        setInstances(list);
        if (list.length > 0) setInstanceId(list[0].id);
      })
      .catch((err) => toastError(String(err)));
    api
      .listWorlds()
      .then(setWorlds)
      .catch(() => setWorlds([]));
  }, []);

  const selected = instances.find((i) => i.id === instanceId) ?? null;

  // Duplicate mod detection for the selected instance (client-side, honest:
  // only exact title/modId/fileName duplicates are reported).
  const modDuplicates = useMemo(() => {
    if (!mods) return [];
    const seen = new Map<string, string[]>();
    for (const m of mods) {
      const keys = [m.modId, m.title].filter(Boolean) as string[];
      for (const k of keys) {
        const norm = k.toLowerCase();
        seen.set(norm, [...(seen.get(norm) ?? []), m.fileName]);
      }
    }
    return [...seen.entries()].filter(([, files]) => files.length > 1);
  }, [mods]);

  // Declared-dependency check: mod ids required by enabled jars vs. mod ids
  // actually present (and enabled). Version ranges inside `depends` are not
  // evaluated — only presence is verified, and the UI says so.
  const modDeps = useMemo(() => {
    if (!mods) return { missing: [] as string[], disabled: [] as string[] };
    const byId = new Map<string, InstalledMod>();
    for (const m of mods) {
      if (m.modId) byId.set(m.modId.toLowerCase(), m);
    }
    const missing = new Set<string>();
    const disabled = new Set<string>();
    for (const m of mods) {
      if (!m.enabled) continue;
      for (const dep of m.depends ?? []) {
        const norm = dep.toLowerCase();
        const target = byId.get(norm);
        if (!target) missing.add(dep);
        else if (!target.enabled) disabled.add(`${dep} (есть, но отключён: ${target.fileName})`);
      }
    }
    return { missing: [...missing], disabled: [...disabled] };
  }, [mods]);

  const refreshInstance = useCallback(() => {
    if (!instanceId) return;
    api.gameDiagnostics(instanceId).then(setDiag).catch(() => {});
    api.installStatusForInstance(instanceId).then(setInstall).catch(() => setInstall(null));
    api.listInstanceMods(instanceId).then(setMods).catch(() => setMods(null));
  }, [instanceId]);

  useEffect(refreshInstance, [refreshInstance]);

  const quickHealthCheck = () => {
    setTab('health');
    setHealthAutoStart((n) => n + 1);
  };

  const runVerify = async () => {
    if (!instanceId) return;
    setVerifyRunning(true);
    try {
      setVerify(await api.verifyInstance(instanceId));
    } catch (err) {
      toastError(String(err));
    } finally {
      setVerifyRunning(false);
    }
  };

  const runWorldCheck = async () => {
    const [iid, world] = worldKey.split('/');
    if (!iid || !world) return;
    setWorldRunning(true);
    try {
      setWorldReport(await api.checkWorld(iid, world));
    } catch (err) {
      toastError(String(err));
    } finally {
      setWorldRunning(false);
    }
  };

  const saveReport = async (report: DiagnosticsReport, label: string) => {
    try {
      const path = await api.saveDiagnosticsReport(report);
      toastOk(`Отчёт сохранён: ${path}`);
    } catch (err) {
      toastError(`${label}: ${String(err)}`);
    }
  };

  const selectedWorld = worldKey ? worlds.find((w) => `${w.instance_id}/${w.world}` === worldKey) : null;

  return (
    <div className="page page--wide">
      <header className="page-header">
        <div>
          <h1>Диагностика</h1>
          <p>
            Центр проверки состояния NextCraft: лаунчер, система, конфигурации,
            моды и миры. Все проверки безопасны — файлы не изменяются.
          </p>
        </div>
        <div className="page-header__actions">
          <button
            type="button"
            className="button button--primary button--lg diag-run-btn"
            onClick={quickHealthCheck}
          >
            Проверить систему
          </button>
        </div>
      </header>

      <div className="tabs">
        <button
          type="button"
          className={`tab ${tab === 'health' ? 'tab--active' : ''}`}
          onClick={() => setTab('health')}
        >
          Центр здоровья
        </button>
        <button
          type="button"
          className={`tab ${tab === 'logs' ? 'tab--active' : ''}`}
          onClick={() => setTab('logs')}
        >
          Логи лаунчера
        </button>
        <button
          type="button"
          className={`tab ${tab === 'checks' ? 'tab--active' : ''}`}
          onClick={() => setTab('checks')}
        >
          Точечные проверки
        </button>
      </div>

      {tab === 'health' && (
        <section className="section-card">
          <header className="section-card__header">
            <h3>System Health Center</h3>
            <p>
              Полная самодиагностика лаунчера: компоненты A–H, прогресс в реальном
              времени, JSON-отчёты в data/logs/diagnostics/.
            </p>
          </header>
          <div className="section-card__body">
            <HealthCenter autoStart={healthAutoStart} />
          </div>
        </section>
      )}

      {tab === 'logs' && (
        <section className="section-card">
          <header className="section-card__header">
            <h3>Логи лаунчера</h3>
            <p>
              Логи самого NextCraft (не Minecraft): launcher, frontend, backend,
              diagnostics, crash. Секреты маскируются при записи и экспорте.
            </p>
          </header>
          <div className="section-card__body">
            <LogsPanel />
          </div>
        </section>
      )}

      {tab === 'checks' && (
        <>
      {/* ---------------- Instance checks ---------------- */}
      <section className="section-card">
        <header className="section-card__header">
          <h3>Игровая конфигурация</h3>
          <p>Файлы Minecraft, загрузчик, моды и состояние запуска.</p>
        </header>
        <div className="section-card__body">
          {instances.length === 0 ? (
            <p className="muted">Конфигураций пока нет — создавать нечего проверять.</p>
          ) : (
            <>
              <div className="install-actions" style={{ marginBottom: 14 }}>
                <select
                  className="select"
                  style={{ maxWidth: '380px' }}
                  value={instanceId}
                  onChange={(e) => {
                    setInstanceId(e.target.value);
                    setVerify(null);
                    setWorldReport(null);
                    setWorldKey('');
                  }}
                >
                  {instances.map((i) => (
                    <option key={i.id} value={i.id}>
                      {i.name} — {i.minecraft_version ?? 'engine'}
                      {i.loader_type ? ` · ${i.loader_type}` : ''}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="button button--ghost button--sm"
                  onClick={refreshInstance}
                >
                  Обновить состояние
                </button>
                {selected && selected.game_type === 'minecraft_original' && (
                  <button
                    type="button"
                    className="button button--primary button--sm"
                    onClick={runVerify}
                    disabled={verifyRunning}
                  >
                    {verifyRunning ? 'Проверка файлов…' : 'Проверить целостность файлов'}
                  </button>
                )}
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
                      <div className="stat-card__label">Модов в папке</div>
                      <div className="stat-card__value">
                        {mods === null ? '—' : mods.length}
                        {modDuplicates.length > 0 && (
                          <span className="badge badge--warn" style={{ marginLeft: 8 }}>
                            {modDuplicates.length} дублей
                          </span>
                        )}
                      </div>
                    </div>
                    <div className="stat-card">
                      <div className="stat-card__label">Crash-отчёты</div>
                      <div className="stat-card__value">
                        {diag ? diag.crash_reports.length : '—'}
                        {diag?.latest_crash_report && (
                          <div className="mono muted" style={{ fontSize: '0.8125rem', marginTop: 4 }}>
                            {diag.latest_crash_report}
                          </div>
                        )}
                      </div>
                    </div>
                  </div>

                  {verify && (
                    <div className="notice" style={{ marginTop: 12 }}>
                      Целостность файлов: проверено {verify.checked}, отсутствует{' '}
                      {verify.missing}, повреждено {verify.corrupt} —{' '}
                      {verify.ok ? 'всё в порядке' : 'найдены проблемы'}.
                      {verify.ok === false && (
                        <div className="muted" style={{ marginTop: 6 }}>
                          Восстановление: переустановите компоненты через карточку
                          конфигурации — пользовательские данные (миры, моды) не затрагиваются.
                        </div>
                      )}
                    </div>
                  )}

                  {(modDeps.missing.length > 0 || modDeps.disabled.length > 0) && (
                    <div className="notice notice--warn" style={{ marginTop: 12 }}>
                      {modDeps.missing.length > 0 && (
                        <>
                          <strong>Отсутствующие зависимости:</strong>
                          {modDeps.missing.map((d) => (
                            <div key={d} className="mono" style={{ fontSize: '0.875rem' }}>
                              {d}
                            </div>
                          ))}
                        </>
                      )}
                      {modDeps.disabled.length > 0 && (
                        <>
                          <strong>Отключённые зависимости:</strong>
                          {modDeps.disabled.map((d) => (
                            <div key={d} className="mono" style={{ fontSize: '0.875rem' }}>
                              {d}
                            </div>
                          ))}
                        </>
                      )}
                      <div className="muted" style={{ marginTop: 6 }}>
                        Проверяется только наличие mod id — диапазоны версий и
                        конфликты внутри игры определяются по логу Minecraft.
                      </div>
                    </div>
                  )}

                  {modDuplicates.length > 0 && (
                    <div className="notice notice--warn" style={{ marginTop: 12 }}>
                      <strong>Возможные дубликаты модов:</strong>
                      {modDuplicates.map(([key, files]) => (
                        <div key={key} className="mono" style={{ fontSize: '0.875rem' }}>
                          {key}: {files.join(', ')}
                        </div>
                      ))}
                      <div className="muted" style={{ marginTop: 6 }}>
                        Дубликаты определяются по метаданным jar (mod id / название).
                        Конфликты внутри игры видны только в логе.
                      </div>
                    </div>
                  )}

                  {install && (
                    <div className="install-progress" style={{ marginTop: 12 }}>
                      <div className="install-progress__bar">
                        <div
                          className="install-progress__fill"
                          style={{ width: `${Math.max(0, Math.min(100, install.percent))}%` }}
                        />
                      </div>
                      <div className="install-progress__meta mono">
                        <span>{install.stage}</span>
                        <span>
                          {install.done}/{install.total} · {Math.round(install.percent)}%
                        </span>
                      </div>
                      {install.error && <p className="notice notice--error">{install.error}</p>}
                    </div>
                  )}

                  <div className="install-actions" style={{ marginTop: 12 }}>
                    <button
                      type="button"
                      className="button button--ghost button--sm"
                      onClick={() => api.openGameLog(selected.id).catch((e) => toastError(String(e)))}
                    >
                      Открыть лог
                    </button>
                    <button
                      type="button"
                      className="button button--ghost button--sm"
                      onClick={() => api.openInstanceFolder(selected.id).catch((e) => toastError(String(e)))}
                    >
                      Папка конфигурации
                    </button>
                    {diag?.latest_crash_report && (
                      <button
                        type="button"
                        className="button button--ghost button--sm"
                        onClick={() => api.openCrashReport(selected.id).catch((e) => toastError(String(e)))}
                      >
                        Crash report
                      </button>
                    )}
                  </div>

                  {diag && diag.log_tail.length > 0 && (
                    <div style={{ marginTop: 10 }}>
                      <button
                        type="button"
                        className="button button--ghost button--sm"
                        onClick={() => setLogTail((v) => !v)}
                      >
                        {logTail ? 'Скрыть лог' : `Показать хвост лога (${diag.log_tail.length} строк)`}
                      </button>
                      {logTail && <pre className="log-tail">{diag.log_tail.join('\n')}</pre>}
                    </div>
                  )}
                </>
              )}
            </>
          )}
        </div>
      </section>

      {/* ---------------- World check ---------------- */}
      <section className="section-card">
        <header className="section-card__header">
          <h3>Проверка мира</h3>
          <p>
            Структурная проверка: level.dat, region-файлы, playerdata, статистика.
            Проверка не изменяет файлы мира. Глубокая проверка чанков внутри
            region-файлов недоступна без распаковки — о ней честно сообщается.
          </p>
        </header>
        <div className="section-card__body">
          {worlds.length === 0 ? (
            <p className="muted">Миров пока нет.</p>
          ) : (
            <>
              <div className="install-actions" style={{ marginBottom: 14 }}>
                <select
                  className="select"
                  style={{ maxWidth: '380px' }}
                  value={worldKey}
                  onChange={(e) => {
                    setWorldKey(e.target.value);
                    setWorldReport(null);
                  }}
                >
                  <option value="">— выберите мир —</option>
                  {worlds.map((w) => (
                    <option key={`${w.instance_id}/${w.world}`} value={`${w.instance_id}/${w.world}`}>
                      {w.display_name} — {w.profile_name}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="button button--primary button--sm"
                  onClick={runWorldCheck}
                  disabled={worldRunning || !worldKey}
                >
                  {worldRunning ? 'Проверка…' : 'Проверить мир'}
                </button>
              </div>
              {selectedWorld && (
                <p className="muted" style={{ marginBottom: 10 }}>
                  Папка: <span className="mono">{selectedWorld.path}</span>
                </p>
              )}
              {worldReport && (
                <>
                  <ReportView report={worldReport} />
                  <div className="install-actions" style={{ marginTop: 12 }}>
                    <button
                      type="button"
                      className="button button--ghost button--sm"
                      onClick={runWorldCheck}
                      disabled={worldRunning}
                    >
                      Повторить
                    </button>
                    <button
                      type="button"
                      className="button button--ghost button--sm"
                      onClick={() => saveReport(worldReport, 'Отчёт по миру')}
                    >
                      Сохранить отчёт
                    </button>
                  </div>
                </>
              )}
            </>
          )}
        </div>
      </section>
        </>
      )}
    </div>
  );
}
