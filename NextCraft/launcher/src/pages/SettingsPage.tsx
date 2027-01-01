import { useCallback, useEffect, useMemo, useState } from 'react';
import { getVersion } from '@tauri-apps/api/app';
import SectionCard from '../components/SectionCard';
import { ACCENTS, BACKGROUNDS, backgroundArt, loadUiPrefs, saveUiPrefs, type UiPrefs } from '../uiPrefs';
import { loadImage, readDataUrl } from '../skin';
import HealthCenter from '../components/HealthCenter';
import { checkForUpdatesManually } from '../components/UpdateBanner';
import LaunchSettings from '../components/LaunchSettings';
import PerformancePage from './PerformancePage';
import JavaPage from './JavaPage';
import LogsPanel from '../components/LogsPanel';
import TextViewer from '../components/TextViewer';
import Modal from '../components/Modal';
import { currentTrack, nextTrack, onMusicChange, previousTrack, refreshTracks } from '../music';
import { toastError, toastOk } from '../components/Toast';
import {
  checkWorld,
  deleteMod,
  ensureDataDir,
  gameDiagnostics,
  installStatusForInstance,
  legacyDataInfo,
  listInstanceMods,
  listInstances,
  listWorlds,
  migrateLegacyData,
  openCrashReport,
  openGameLog,
  openMusicFolder,
  readCrashReport,
  readGameLog,
  openInstanceFolder,
  runSystemDiagnostics,
  saveDiagnosticsReport,
  verifyInstance,
} from '../api';
import type {
  DataDirInfo,
  DiagnosticsReport,
  GameDiagnostics,
  InstallState,
  Instance,
  InstalledMod,
  LegacyDataInfo,
  MigrationReport,
  VerifyReport,
  WorldInfo,
} from '../types';

interface Props {
  dataDir: DataDirInfo | null;
  onDataDirChanged: () => void;
}

type SettingsTab = 'general' | 'java' | 'storage' | 'diagnostics';
type DiagSubTab = 'health' | 'logs' | 'checks';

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

const TABS: { id: SettingsTab; label: string }[] = [
  { id: 'general', label: 'Общие' },
  { id: 'java', label: 'Java и память' },
  { id: 'storage', label: 'Хранилище' },
  { id: 'diagnostics', label: 'Диагностика' },
];

export default function SettingsPage({ dataDir, onDataDirChanged }: Props) {
  const [appVersion, setAppVersion] = useState('');
  useEffect(() => {
    getVersion().then(setAppVersion).catch(() => undefined);
  }, []);
  const [tab, setTab] = useState<SettingsTab>('general');
  const [diagSubTab, setDiagSubTab] = useState<DiagSubTab>('health');
  const [ensuring, setEnsuring] = useState(false);
  const [message, setMessage] = useState<string | undefined>();
  const [error, setError] = useState<string | undefined>();
  const [legacy, setLegacy] = useState<LegacyDataInfo | null>(null);
  const [migrating, setMigrating] = useState(false);
  const [migrationResult, setMigrationResult] = useState<MigrationReport | null>(null);

  // Diagnostics state
  const [instances, setInstances] = useState<Instance[]>([]);
  const [instanceId, setInstanceId] = useState('');
  const [worlds, setWorlds] = useState<WorldInfo[]>([]);
  const [worldKey, setWorldKey] = useState('');
  const [verify, setVerify] = useState<VerifyReport | null>(null);
  const [verifyRunning, setVerifyRunning] = useState(false);
  const [diag, setDiag] = useState<GameDiagnostics | null>(null);
  const [install, setInstall] = useState<InstallState | null>(null);
  const [mods, setMods] = useState<InstalledMod[] | null>(null);
  const [logTail, setLogTail] = useState(false);
  const [viewer, setViewer] = useState<{ title: string; text: string } | null>(null);
  const [dupOpen, setDupOpen] = useState(false);
  const [dupConfirm, setDupConfirm] = useState<string | null>(null);
  const [worldReport, setWorldReport] = useState<DiagnosticsReport | null>(null);
  const [worldRunning, setWorldRunning] = useState(false);
  const [systemReport, setSystemReport] = useState<DiagnosticsReport | null>(null);
  const [systemRunning, setSystemRunning] = useState(false);

  useEffect(() => {
    legacyDataInfo()
      .then(setLegacy)
      .catch(() => setLegacy(null));
  }, []);

  // Load diagnostics data when diagnostics tab is active
  useEffect(() => {
    if (tab === 'diagnostics') {
      listInstances()
        .then((list) => {
          setInstances(list);
          if (list.length > 0) setInstanceId(list[0].id);
        })
        .catch((err) => toastError(String(err)));
      listWorlds()
        .then(setWorlds)
        .catch(() => setWorlds([]));
    }
  }, [tab]);

  const selected = instances.find((i) => i.id === instanceId) ?? null;

  // Duplicate mod detection
  const modDuplicates = useMemo(() => {
    if (!mods) return [];
    const seen = new Map<string, InstalledMod[]>();
    for (const m of mods) {
      const key = (m.modId || m.title || m.fileName).toLowerCase();
      seen.set(key, [...(seen.get(key) ?? []), m]);
    }
    return [...seen.entries()].filter(([, group]) => group.length > 1);
  }, [mods]);

  const showLog = () => {
    if (!selected) return;
    readGameLog(selected.id)
      .then((text) => setViewer({ title: `Лог игры — ${selected.name}`, text }))
      .catch((e) => toastError(String(e)));
  };

  const showCrash = (name: string) => {
    if (!selected) return;
    readCrashReport(selected.id, name)
      .then((text) => setViewer({ title: `Crash-отчёт: ${name}`, text }))
      .catch((e) => toastError(String(e)));
  };

  const removeDuplicate = async (fileName: string) => {
    if (!selected) return;
    try {
      await deleteMod(selected.id, fileName, fileName);
      toastOk(`Удалён: ${fileName}`);
      setDupConfirm(null);
      refreshInstance();
    } catch (err) {
      toastError(String(err));
    }
  };

  // Dependency check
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
    gameDiagnostics(instanceId).then(setDiag).catch(() => {});
    installStatusForInstance(instanceId).then(setInstall).catch(() => setInstall(null));
    listInstanceMods(instanceId).then(setMods).catch(() => setMods(null));
  }, [instanceId]);

  useEffect(refreshInstance, [refreshInstance, instanceId]);

  const handleEnsure = async () => {
    setEnsuring(true);
    setError(undefined);
    setMessage(undefined);
    try {
      const result = await ensureDataDir();
      setMessage(
        result.rootExisted
          ? `Структура уже существовала: ${result.path}`
          : `Создано каталогов: ${result.createdDirs.length}. Путь: ${result.path}`,
      );
      onDataDirChanged();
    } catch (err) {
      setError(String(err));
    } finally {
      setEnsuring(false);
    }
  };

  const handleMigrate = async () => {
    setMigrating(true);
    setError(undefined);
    setMigrationResult(null);
    try {
      const report = await migrateLegacyData();
      setMigrationResult(report);
      setLegacy(await legacyDataInfo().catch(() => null));
      onDataDirChanged();
    } catch (err) {
      setError(String(err));
    } finally {
      setMigrating(false);
    }
  };

  // Diagnostics functions
  const runVerify = async () => {
    if (!instanceId) return;
    setVerifyRunning(true);
    try {
      setVerify(await verifyInstance(instanceId));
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
      setWorldReport(await checkWorld(iid, world));
    } catch (err) {
      toastError(String(err));
    } finally {
      setWorldRunning(false);
    }
  };

  const runSystemCheck = async () => {
    setSystemRunning(true);
    try {
      setSystemReport(await runSystemDiagnostics());
    } catch (err) {
      toastError(String(err));
    } finally {
      setSystemRunning(false);
    }
  };

  const saveReport = async (report: DiagnosticsReport, label: string) => {
    try {
      const path = await saveDiagnosticsReport(report);
      toastOk(`Отчёт сохранён: ${path}`);
    } catch (err) {
      toastError(`${label}: ${String(err)}`);
    }
  };

  return (
    <div className="page page--narrow">
      <header className="page-header">
        <div>
          <h1>Настройки</h1>
          <p className="muted">Параметры Launcher и системы.</p>
        </div>
      </header>

      <div className="tabs">
        {TABS.map((t) => (
          <button
            key={t.id}
            type="button"
            className={`tab ${tab === t.id ? 'tab--active' : ''}`}
            onClick={() => setTab(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {tab === 'general' && (
        <>
          <SectionCard title="Общие" description="Язык и базовые параметры интерфейса.">
            <div className="settings-list">
              <label className="settings-row">
                <span>Язык</span>
                <select className="select select--sm" disabled>
                  <option>Русский</option>
                  <option>English</option>
                </select>
              </label>
              <div className="settings-row">
                <span>Версия лаунчера: {appVersion || '…'}</span>
                <button type="button" className="button button--ghost button--sm" onClick={checkForUpdatesManually}>
                  Проверить обновления
                </button>
              </div>
            </div>
          </SectionCard>

          <AppearanceSettings />

          <AnimationSettings />

          <MusicSettings />
        </>
      )}

      {tab === 'java' && (
        <div className="settings-embed">
          <LaunchSettings />
          <PerformancePage />
          <JavaPage />
        </div>
      )}

      {tab === 'storage' && (
        <>
          <SectionCard
            title="Папки"
            description="Portable data directory: папка data рядом с исполняемым файлом лаунчера. Все игровые данные (Java, версии, библиотеки, assets, моды, миры, логи) хранятся внутри неё — лаунчер можно переносить на другой диск или компьютер."
          >
            <div className="settings-list">
              <div className="settings-row">
                <span>Data dir</span>
                <span className="mono">{dataDir ? dataDir.path : 'Загрузка…'}</span>
              </div>
              <div className="settings-row">
                <span>Существует</span>
                <span className="mono">{dataDir ? (dataDir.exists ? 'да' : 'нет') : '—'}</span>
              </div>
              <div className="settings-row">
                <span />
                <button type="button" className="button button--primary" onClick={handleEnsure} disabled={ensuring}>
                  {ensuring ? 'Создание…' : 'Создать структуру данных'}
                </button>
              </div>
              {message && <p className="notice notice--ok">{message}</p>}
              {error && <p className="notice notice--error">{error}</p>}
            </div>
          </SectionCard>

          <SectionCard
            title="Миграция данных"
            description="Ранние версии хранели данные в %APPDATA%/NextCraft. Перенос скопирует файлы в папку data, проверит целостность и сохранит старую папку как резервную копию — исходные файлы не удаляются."
          >
            <div className="settings-list">
              <div className="settings-row">
                <span>Старые данные</span>
                <span className="mono">
                  {legacy === null
                    ? '…'
                    : legacy.exists
                      ? `${legacy.path} — ${legacy.files} файлов, ${(legacy.bytes / 1024 / 1024).toFixed(1)} МБ`
                      : legacy.migrated
                        ? 'уже перенесены'
                        : 'не найдены'}
                </span>
              </div>
              {legacy?.exists && (
                <div className="settings-row">
                  <span />
                  <button
                    type="button"
                    className="button button--primary"
                    onClick={handleMigrate}
                    disabled={migrating}
                  >
                    {migrating ? 'Перенос…' : 'Перенести в папку лаунчера'}
                  </button>
                </div>
              )}
              {migrationResult && (
                <p className="notice notice--ok">
                  Перенесено файлов: {migrationResult.migratedFiles}
                  {migrationResult.skippedExisting > 0 && `, пропущено существующих: ${migrationResult.skippedExisting}`}
                  {migrationResult.conflicts > 0 && `, конфликтов (сохранены новые данные): ${migrationResult.conflicts}`}
                  {' '}. Резервная копия: {migrationResult.backupPath}
                </p>
              )}
            </div>
          </SectionCard>

          <SectionCard title="Резервные копии" description="Резервные копии сборок перед опасными изменениями.">
            <div className="settings-list">
              <label className="settings-row">
                <span>Автобэкап перед удалением</span>
                <input type="checkbox" defaultChecked disabled />
              </label>
              <div className="settings-row">
                <span>Каталог</span>
                <span className="mono muted">data/backups</span>
              </div>
            </div>
          </SectionCard>
        </>
      )}

      {tab === 'diagnostics' && (
        <>
          <div className="tabs">
            <button
              type="button"
              className={`tab ${diagSubTab === 'health' ? 'tab--active' : ''}`}
              onClick={() => setDiagSubTab('health')}
            >
              Центр здоровья
            </button>
            <button
              type="button"
              className={`tab ${diagSubTab === 'logs' ? 'tab--active' : ''}`}
              onClick={() => setDiagSubTab('logs')}
            >
              Логи лаунчера
            </button>
            <button
              type="button"
              className={`tab ${diagSubTab === 'checks' ? 'tab--active' : ''}`}
              onClick={() => setDiagSubTab('checks')}
            >
              Точечные проверки
            </button>
          </div>

          {diagSubTab === 'health' && (
            <SectionCard
              title="System Health Center"
              description="Полная самодиагностика лаунчера: компоненты A–H, прогресс в реальном времени, JSON-отчёты в data/logs/diagnostics/."
            >
              <div className="section-card__body">
                <HealthCenter />
              </div>
            </SectionCard>
          )}

          {diagSubTab === 'logs' && (
            <SectionCard
              title="Логи лаунчера"
              description="Логи самого NextCraft (не Minecraft): launcher, frontend, backend, diagnostics, crash. Секреты маскируются при записи и экспорте."
            >
              <div className="section-card__body">
                <LogsPanel />
              </div>
            </SectionCard>
          )}

          {diagSubTab === 'checks' && (
            <>
              {/* System Check */}
              <SectionCard
                title="Системная диагностика"
                description="Проверка всех компонентов лаунчера в один клик."
              >
                <div className="section-card__body">
                  <div className="install-actions">
                    <button
                      type="button"
                      className="button button--primary button--lg diag-run-btn"
                      onClick={runSystemCheck}
                      disabled={systemRunning}
                    >
                      {systemRunning ? 'Проверка…' : 'Запустить полную диагностику'}
                    </button>
                  </div>
                  {systemReport && (
                    <>
                      <div style={{ marginTop: 16 }}>
                        <ReportView report={systemReport} />
                      </div>
                      <div className="install-actions" style={{ marginTop: 12 }}>
                        <button
                          type="button"
                          className="button button--ghost button--sm"
                          onClick={() => saveReport(systemReport, 'Системный отчёт')}
                        >
                          Сохранить отчёт
                        </button>
                      </div>
                    </>
                  )}
                </div>
              </SectionCard>

              {/* Instance checks */}
              <SectionCard
                title="Игровая конфигурация"
                description="Файлы Minecraft, загрузчик, моды и состояние запуска."
              >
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
                                  <>
                                    <span className="badge badge--warn" style={{ marginLeft: 8 }}>
                                      {modDuplicates.length} дублей
                                    </span>
                                    <div style={{ marginTop: 6 }}>
                                      <button type="button" className="button button--ghost button--sm" onClick={() => setDupOpen(true)}>
                                        Показать дубли
                                      </button>
                                    </div>
                                  </>
                                )}
                              </div>
                            </div>
                            <div className="stat-card">
                              <div className="stat-card__label">Crash-отчёты</div>
                              <div className="stat-card__value">
                                {diag ? diag.crash_reports.length : '—'}
                                {diag && diag.crash_reports.length > 0 && (
                                  <div style={{ marginTop: 6, display: 'flex', flexDirection: 'column', gap: 4, alignItems: 'flex-start' }}>
                                    {diag.crash_reports.slice(0, 5).map((name) => (
                                      <button key={name} type="button" className="button button--ghost button--sm mono" onClick={() => showCrash(name)}>
                                        {name}
                                      </button>
                                    ))}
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

                          {dupOpen && selected && (
                            <Modal title={`Дубли модов — ${selected.name}`} onClose={() => { setDupOpen(false); setDupConfirm(null); }}>
                              {modDuplicates.length === 0 ? (
                                <p className="muted">Дублей не осталось.</p>
                              ) : (
                                <div className="settings-list">
                                  <p className="muted">
                                    Моды с одинаковым mod id лежат в папке <span className="mono">mods</span> этой сборки по нескольку
                                    раз. Обычно оставляют одну, свежую версию, а остальные удаляют.
                                  </p>
                                  {modDuplicates.map(([key, group]) => (
                                    <div key={key} className="panel" style={{ padding: 10 }}>
                                      <strong>{group[0].title || key}</strong>
                                      <span className="muted"> · {key}</span>
                                      {group.map((m) => (
                                        <div key={m.fileName} className="settings-row">
                                          <span>
                                            <span className="mono">mods/{m.fileName}</span>
                                            <span className="muted">
                                              {' '}
                                              · версия {m.version || '?'} · {(m.size / 1024 / 1024).toFixed(1)} МБ
                                              {!m.enabled && ' · отключён'}
                                            </span>
                                          </span>
                                          {dupConfirm === m.fileName ? (
                                            <span style={{ display: 'flex', gap: 6 }}>
                                              <button type="button" className="button button--danger button--sm" onClick={() => removeDuplicate(m.fileName)}>
                                                Точно удалить
                                              </button>
                                              <button type="button" className="button button--ghost button--sm" onClick={() => setDupConfirm(null)}>
                                                Отмена
                                              </button>
                                            </span>
                                          ) : (
                                            <button type="button" className="button button--danger button--sm" onClick={() => setDupConfirm(m.fileName)}>
                                              Удалить
                                            </button>
                                          )}
                                        </div>
                                      ))}
                                    </div>
                                  ))}
                                </div>
                              )}
                            </Modal>
                          )}

                          {viewer && <TextViewer title={viewer.title} text={viewer.text} onClose={() => setViewer(null)} />}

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
                              onClick={() => openGameLog(selected.id).catch((e) => toastError(String(e)))}
                            >
                              Открыть лог
                            </button>
                            <button type="button" className="button button--ghost button--sm" onClick={showLog}>
                              Смотреть лог здесь
                            </button>
                            <button
                              type="button"
                              className="button button--ghost button--sm"
                              onClick={() => openInstanceFolder(selected.id).catch((e) => toastError(String(e)))}
                            >
                              Папка конфигурации
                            </button>
                            {diag?.latest_crash_report && (
                              <button
                                type="button"
                                className="button button--ghost button--sm"
                                onClick={() => openCrashReport(selected.id).catch((e) => toastError(String(e)))}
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
              </SectionCard>

              {/* World check */}
              <SectionCard
                title="Проверка мира"
                description="Структурная проверка: level.dat, region-файлы, playerdata, статистика. Проверка не изменяет файлы мира."
              >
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
                          disabled={worldRunning}
                        >
                          {worldRunning ? 'Проверка…' : 'Проверить мир'}
                        </button>
                      </div>
                      {worldReport && (
                        <>
                          <div style={{ marginTop: 16 }}>
                            <ReportView report={worldReport} />
                          </div>
                          <div className="install-actions" style={{ marginTop: 12 }}>
                            <button
                              type="button"
                              className="button button--ghost button--sm"
                              onClick={() => saveReport(worldReport, 'Отчёт мира')}
                            >
                              Сохранить отчёт
                            </button>
                          </div>
                        </>
                      )}
                    </>
                  )}
                </div>
              </SectionCard>
            </>
          )}
        </>
      )}
    </div>
  );
}

function AnimationSettings() {
  const [prefs, setPrefs] = useState<UiPrefs>(loadUiPrefs);
  const update = (patch: Partial<UiPrefs>) => {
    const next = { ...loadUiPrefs(), ...patch };
    setPrefs(next);
    saveUiPrefs(next);
  };
  const enabled = prefs.motion === 'on';
  const systemReduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const toggles = [
    ['stagger', 'Плавное появление карточек'],
    ['hover', 'Эффекты при наведении'],
    ['drift', 'Движение картинок на фоне (нагружает компьютер)'],
  ] as const;

  return (
    <SectionCard title="Анимации и звук" description="Движение элементов интерфейса и звук кнопок. Применяется сразу.">
      <div className="settings-list">
        {systemReduced && (
          <p className="notice">В Windows отключены эффекты анимации, поэтому лаунчер их не показывает.</p>
        )}
        <label className="settings-row">
          <span>Анимации</span>
          <input
            type="checkbox"
            className="switch"
            checked={enabled}
            onChange={(e) => update({ motion: e.target.checked ? 'on' : 'off' })}
          />
        </label>
        <label className="settings-row">
          <span>Скорость анимаций</span>
          <select
            className="select select--sm"
            value={prefs.speed}
            disabled={!enabled}
            onChange={(e) => update({ speed: e.target.value as UiPrefs['speed'] })}
          >
            <option value="slow">Медленно</option>
            <option value="normal">Обычно</option>
            <option value="fast">Быстро</option>
          </select>
        </label>
        <label className="settings-row">
          <span>Анимированные фоны главной</span>
          <input
            type="checkbox"
            className="switch"
            checked={prefs.animatedBg}
            disabled={!enabled}
            onChange={(e) => update({ animatedBg: e.target.checked })}
          />
        </label>
        <label className="settings-row">
          <span>Звук нажатия кнопок</span>
          <input type="checkbox" className="switch" checked={prefs.sound} onChange={(e) => update({ sound: e.target.checked })} />
        </label>
        {toggles.map(([key, label]) => (
          <label key={key} className="settings-row">
            <span>{label}</span>
            <input
              type="checkbox"
              className="switch"
              checked={prefs[key]}
              disabled={!enabled}
              onChange={(e) => update({ [key]: e.target.checked })}
            />
          </label>
        ))}
      </div>
    </SectionCard>
  );
}

function MusicSettings() {
  const [prefs, setPrefs] = useState<UiPrefs>(loadUiPrefs);
  const [tracks, setTracks] = useState<{ file: string; name: string }[] | null>(null);
  const [playing, setPlaying] = useState(currentTrack());
  const update = (patch: Partial<UiPrefs>) => {
    const next = { ...loadUiPrefs(), ...patch };
    setPrefs(next);
    saveUiPrefs(next);
  };
  const reload = () => {
    refreshTracks().then(setTracks);
  };

  useEffect(() => {
    reload();
    return onMusicChange(() => setPlaying(currentTrack()));
  }, []);

  const playingName = tracks?.find((t) => t.file === playing)?.name;

  return (
    <SectionCard
      title="Фоновая музыка"
      description="Музыка играет, пока открыт лаунчер. Файлы кладите в папку музыки: MP3, OGG, WAV, M4A, FLAC."
    >
      <div className="settings-list">
        <label className="settings-row">
          <span>Включить музыку</span>
          <input type="checkbox" className="switch" checked={prefs.music} onChange={(e) => update({ music: e.target.checked })} />
        </label>
        <label className="settings-row">
          <span>Громкость: {prefs.musicVolume}%</span>
          <input
            type="range"
            min={0}
            max={100}
            step={1}
            className="range"
            value={prefs.musicVolume}
            onChange={(e) => update({ musicVolume: Number(e.target.value) })}
          />
        </label>
        <label className="settings-row">
          <span>Порядок</span>
          <select className="select select--sm" value={prefs.musicMode} onChange={(e) => update({ musicMode: e.target.value as UiPrefs['musicMode'] })}>
            <option value="sequence">Все треки по очереди</option>
            <option value="shuffle">Вперемешку</option>
            <option value="repeat">Один трек на повторе</option>
          </select>
        </label>
        <label className="settings-row">
          <span>{prefs.musicMode === 'repeat' ? 'Трек на повторе' : 'Начинать с трека'}</span>
          <select
            className="select select--sm"
            value={prefs.musicTrack}
            disabled={!tracks || tracks.length === 0}
            onChange={(e) => update({ musicTrack: e.target.value })}
          >
            <option value="">Авто (ночной трек, иначе первый)</option>
            {(tracks ?? []).map((t) => (
              <option key={t.file} value={t.file}>
                {t.name}
              </option>
            ))}
          </select>
        </label>
        <div className="settings-row">
          <span>{tracks === null ? 'Ищу треки…' : tracks.length === 0 ? 'Треков нет: положите файлы в папку музыки' : `Треков: ${tracks.length}${playingName && prefs.music ? ` · играет: ${playingName}` : ''}`}</span>
          <span style={{ display: 'flex', gap: 8 }}>
            <button type="button" className="button button--ghost button--sm" onClick={previousTrack} disabled={!prefs.music || !tracks?.length}>
              ⏮
            </button>
            <button type="button" className="button button--ghost button--sm" onClick={nextTrack} disabled={!prefs.music || !tracks?.length}>
              ⏭
            </button>
            <button type="button" className="button button--ghost button--sm" onClick={() => openMusicFolder().catch((e) => toastError(String(e)))}>
              Папка с музыкой
            </button>
            <button type="button" className="button button--ghost button--sm" onClick={reload}>
              Обновить список
            </button>
          </span>
        </div>
      </div>
    </SectionCard>
  );
}

function AppearanceSettings() {
  const [prefs, setPrefs] = useState<UiPrefs>(loadUiPrefs);
  const update = (patch: Partial<UiPrefs>) => {
    // Re-read so that changes made by the animation card are not overwritten.
    const next = { ...loadUiPrefs(), ...patch };
    try {
      saveUiPrefs(next);
      setPrefs(next);
    } catch {
      toastError('Не удалось сохранить: картинка слишком большая.');
    }
  };

  const uploadBackground = async (file: File | undefined) => {
    if (!file) return;
    try {
      const image = await loadImage(await readDataUrl(file));
      const scale = Math.min(1, 1280 / image.width);
      const canvas = document.createElement('canvas');
      canvas.width = Math.round(image.width * scale);
      canvas.height = Math.round(image.height * scale);
      canvas.getContext('2d')?.drawImage(image, 0, 0, canvas.width, canvas.height);
      update({ background: 'custom', customBackground: canvas.toDataURL('image/jpeg', 0.85) });
    } catch (err) {
      toastError(String(err));
    }
  };

  const themes = [
    ['dark', 'Тёмная'],
    ['light', 'Светлая'],
    ['system', 'Системная'],
  ] as const;

  return (
    <SectionCard title="Внешний вид" description="Тема, фон главной страницы и акцентный цвет. Применяется сразу.">
      <div className="settings-list">
        <span className="settings-label">Тема интерфейса</span>
        <div className="choices">
          {themes.map(([id, label]) => (
            <button key={id} type="button" className={`choice ${prefs.theme === id ? 'choice--active' : ''}`} onClick={() => update({ theme: id })}>
              {label}
            </button>
          ))}
        </div>
        <span className="settings-label">Фон главной</span>
        <div className="choices">
          {BACKGROUNDS.map((bg) => (
            <button key={bg.id} type="button" className={`choice ${prefs.background === bg.id ? 'choice--active' : ''}`} onClick={() => update({ background: bg.id })}>
              <img className="choice__preview" src={backgroundArt(bg.id, prefs)} alt="" />
              {bg.label}
            </button>
          ))}
          <label className={`choice ${prefs.background === 'custom' ? 'choice--active' : ''}`}>
            {prefs.customBackground ? <img className="choice__preview" src={prefs.customBackground} alt="" /> : <span className="choice__preview">+</span>}
            Свой фон
            <input type="file" accept="image/*" hidden onChange={(e) => uploadBackground(e.target.files?.[0])} />
          </label>
        </div>
        <span className="settings-label">Зимнее оформление</span>
        <label className="settings-row">
          <span>Зимняя тема: сугробы, снег на карточках, гирлянда</span>
          <input type="checkbox" className="switch" checked={prefs.winter} onChange={(e) => update({ winter: e.target.checked })} />
        </label>
        <label className="settings-row">
          <span>Падающий снег на всех страницах (по умолчанию включён зимой, декабрь–февраль)</span>
          <input
            type="checkbox"
            className="switch"
            checked={prefs.snowfall}
            disabled={prefs.motion !== 'on'}
            onChange={(e) => update({ snowfall: e.target.checked, snowfallManual: true })}
          />
        </label>
        <label className="settings-row">
          <span>Размер снега: {['точки', 'мелкие снежинки', 'снежинки', 'крупные снежинки', 'огромные снежинки'][prefs.snowSize - 1]}</span>
          <input
            type="range"
            min={1}
            max={5}
            step={1}
            className="range"
            value={prefs.snowSize}
            disabled={!prefs.snowfall || prefs.motion !== 'on'}
            onChange={(e) => update({ snowSize: Number(e.target.value) })}
          />
        </label>
        <span className="settings-label">Акцентный цвет</span>
        <div className="choices">
          {ACCENTS.map((accent) => (
            <button
              key={accent.color}
              type="button"
              className={`swatch ${prefs.accent === accent.color ? 'swatch--active' : ''}`}
              style={{ background: accent.color }}
              title={accent.label}
              aria-label={accent.label}
              onClick={() => update({ accent: accent.color })}
            />
          ))}
          <input type="color" className="swatch swatch--custom" title="Свой цвет" value={prefs.accent} onChange={(e) => update({ accent: e.target.value })} />
        </div>
      </div>
    </SectionCard>
  );
}
