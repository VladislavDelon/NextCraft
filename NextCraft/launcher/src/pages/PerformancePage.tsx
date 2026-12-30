import { useCallback, useEffect, useState } from 'react';
import { toastOk } from '../components/Toast';
import * as api from '../api';
import type { Instance, SystemInfo } from '../types';

const MIN_MB = 1024;
const MAX_MB = 32768;
const WARN_LOW_MB = 2048;
const WARN_HIGH_RATIO = 0.75; // warn if manual RAM > 75% of total

function formatGb(bytes: number): string {
  if (bytes <= 0) return '—';
  return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
}

function ramWarning(mb: number, totalMb: number): string | null {
  if (mb < WARN_LOW_MB) return 'Слишком мало памяти — Minecraft может работать нестабильно.';
  if (totalMb > 0 && mb > totalMb * WARN_HIGH_RATIO)
    return 'Выделено больше 75% общей RAM — ОС и другим приложениям может не хватить памяти.';
  return null;
}

export default function PerformancePage() {
  const [sys, setSys] = useState<SystemInfo | null>(null);
  const [recommended, setRecommended] = useState<number | null>(null);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [settings, setSettings] = useState<Record<string, unknown>>({});
  const [error, setError] = useState<string | null>(null);

  // Global default RAM (per-user settings).
  const [ramMode, setRamMode] = useState<'auto' | 'manual'>('auto');
  const [ramMb, setRamMb] = useState(4096);
  const [savingGlobal, setSavingGlobal] = useState(false);

  // Per-instance edit state.
  const [editId, setEditId] = useState<string | null>(null);
  const [editMode, setEditMode] = useState<'auto' | 'manual'>('auto');
  const [editMb, setEditMb] = useState(4096);
  const [savingInstance, setSavingInstance] = useState(false);

  const refresh = useCallback(() => {
    api.systemInfo().then(setSys).catch((e) => setError(String(e)));
    api.recommendedMemoryMb().then(setRecommended).catch(() => {});
    api.listInstances().then(setInstances).catch(() => {});
    api.getUserSettings().then(setSettings).catch(() => {});
  }, []);

  useEffect(refresh, [refresh]);

  useEffect(() => {
    const mode = settings.ramMode === 'manual' ? 'manual' : 'auto';
    setRamMode(mode);
    const mb = typeof settings.ramMb === 'number' ? settings.ramMb : recommended ?? 4096;
    setRamMb(Math.min(MAX_MB, Math.max(MIN_MB, mb)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings, recommended]);

  const totalMb = sys ? Math.round(sys.totalRamBytes / 1024 / 1024) : 0;

  const saveGlobal = async () => {
    setSavingGlobal(true);
    setError(null);
    try {
      // Re-read: other cards on this tab save into the same settings file.
      const current = await api.getUserSettings();
      const next = { ...current, ramMode, ramMb: ramMode === 'manual' ? ramMb : recommended ?? ramMb };
      const saved = await api.setUserSettings(next);
      setSettings(saved);
      toastOk('Настройки памяти сохранены');
    } catch (e) {
      setError(String(e));
    } finally {
      setSavingGlobal(false);
    }
  };

  const startEdit = (i: Instance) => {
    setEditId(i.id);
    setEditMode(i.memory_settings.mode === 'auto' ? 'auto' : 'manual');
    setEditMb(i.memory_settings.memory_mb || recommended || 4096);
  };

  const saveInstance = async (i: Instance) => {
    setSavingInstance(true);
    setError(null);
    try {
      await api.updateInstanceSettings({
        id: i.id,
        patch: {
          memory_settings: {
            memory_mb: editMode === 'manual' ? editMb : (recommended ?? 4096),
            mode: editMode,
          },
        },
      });
      setEditId(null);
      toastOk(`Память для «${i.name}» обновлена`);
      api.listInstances().then(setInstances).catch(() => {});
    } catch (e) {
      setError(String(e));
    } finally {
      setSavingInstance(false);
    }
  };

  const globalWarning = ramMode === 'manual' ? ramWarning(ramMb, totalMb) : null;

  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>Производительность</h1>
          <p className="muted">
            Автоматическое и ручное управление памятью для Minecraft. Настройки
            применяются к новым запускам — уже работающая игра не затрагивается.
          </p>
        </div>
      </header>

      {error && <div className="notice notice--error">{error}</div>}

      <section className="section-card">
        <header className="section-card__header">
          <h3>Система</h3>
          <p>Данные определяются автоматически при каждом запуске лаунчера.</p>
        </header>
        <div className="section-card__body">
          <div className="stat-grid">
            <div className="stat-card">
              <div className="stat-card__label">Операционная система</div>
              <div className="stat-card__value" style={{ fontSize: '1.0625rem' }}>
                {sys ? `${sys.os} ${sys.osVersion}` : 'Определение…'}
              </div>
            </div>
            <div className="stat-card">
              <div className="stat-card__label">Архитектура</div>
              <div className="stat-card__value">{sys?.arch ?? '—'}</div>
            </div>
            <div className="stat-card">
              <div className="stat-card__label">Оперативная память</div>
              <div className="stat-card__value">
                {sys ? formatGb(sys.totalRamBytes) : '—'}
                <div className="muted" style={{ fontSize: '0.875rem', fontWeight: 400 }}>
                  доступно {sys ? formatGb(sys.availableRamBytes) : '—'}
                </div>
              </div>
            </div>
            <div className="stat-card">
              <div className="stat-card__label">Процессор</div>
              <div className="stat-card__value">
                {sys ? `${sys.cpuCores} ядер / ${sys.logicalCpus} потоков` : '—'}
              </div>
            </div>
          </div>
          <p className="muted" style={{ marginTop: 12 }}>
            Рекомендуемая память для Minecraft:{' '}
            <strong>{recommended ? `${recommended} MB` : '—'}</strong>
            {recommended && totalMb > 0 && (
              <span> ({Math.round((recommended / totalMb) * 100)}% от общей RAM)</span>
            )}
            {' '}— рассчитано консервативно: остаётся запас для ОС и других программ.
          </p>
        </div>
      </section>

      <section className="section-card">
        <header className="section-card__header">
          <h3>Память по умолчанию</h3>
          <p>Глобальное значение для новых конфигураций этого пользователя.</p>
        </header>
        <div className="section-card__body settings-list">
          <div className="settings-row">
            <span>Режим</span>
            <div className="tabs">
              <button
                type="button"
                className={`tab ${ramMode === 'auto' ? 'tab--active' : ''}`}
                onClick={() => setRamMode('auto')}
              >
                AUTO{recommended ? ` (${recommended} MB)` : ''}
              </button>
              <button
                type="button"
                className={`tab ${ramMode === 'manual' ? 'tab--active' : ''}`}
                onClick={() => setRamMode('manual')}
              >
                MANUAL
              </button>
            </div>
          </div>
          {ramMode === 'manual' && (
            <>
              <div className="settings-row">
                <span>Объём</span>
                <div className="ram-control">
                  <input
                    type="range"
                    min={MIN_MB}
                    max={MAX_MB}
                    step={512}
                    value={ramMb}
                    onChange={(e) => setRamMb(Number(e.target.value))}
                  />
                  <input
                    className="input input--sm ram-control__input"
                    type="number"
                    min={MIN_MB}
                    max={MAX_MB}
                    step={512}
                    value={ramMb}
                    onChange={(e) =>
                      setRamMb(Math.min(MAX_MB, Math.max(MIN_MB, Number(e.target.value) || MIN_MB)))
                    }
                  />
                  <span className="muted">MB</span>
                </div>
              </div>
              <div className="settings-row">
                <span>Быстрый выбор</span>
                <div className="choices">
                  {[2, 4, 6, 8, 12, 16].map((gb) => (
                    <button key={gb} type="button" className={`button button--sm ${ramMb === gb * 1024 ? 'button--success' : 'button--ghost'}`} disabled={totalMb > 0 && gb * 1024 > totalMb} onClick={() => setRamMb(gb * 1024)}>
                      {gb} ГБ
                    </button>
                  ))}
                </div>
              </div>
              {globalWarning && <p className="notice notice--warn">{globalWarning}</p>}
            </>
          )}
          <div className="settings-row">
            <span />
            <button
              type="button"
              className="button button--primary"
              onClick={saveGlobal}
              disabled={savingGlobal}
            >
              {savingGlobal ? 'Сохранение…' : 'Сохранить'}
            </button>
          </div>
        </div>
      </section>

      <section className="section-card">
        <header className="section-card__header">
          <h3>Память по конфигурациям</h3>
          <p>
            Каждая конфигурация может использовать AUTO или своё ручное значение.
            Изменения применяются при следующем запуске игры.
          </p>
        </header>
        <div className="section-card__body">
          {instances.length === 0 ? (
            <p className="muted">Конфигураций пока нет.</p>
          ) : (
            <div className="user-list">
              {instances.map((i) => {
                const mode = i.memory_settings.mode === 'auto' ? 'auto' : 'manual';
                const mb = i.memory_settings.memory_mb;
                const warn = mode === 'manual' ? ramWarning(mb, totalMb) : null;
                const editing = editId === i.id;
                return (
                  <div key={i.id} className="user-row">
                    <div className="user-row__info">
                      <span className="user-row__name">{i.name}</span>
                      {i.minecraft_version && (
                        <span className="muted">MC {i.minecraft_version}</span>
                      )}
                      {i.loader_type && i.loader_type !== 'vanilla' && (
                        <span className="badge badge--loader">{i.loader_type}</span>
                      )}
                      <span className={`badge ${mode === 'auto' ? 'badge--ok' : 'badge--status'}`}>
                        {mode === 'auto' ? `AUTO${recommended ? ` · ~${recommended} MB` : ''}` : `MANUAL · ${mb} MB`}
                      </span>
                      {warn && <span className="badge badge--warn">внимание</span>}
                    </div>
                    <div className="user-row__actions">
                      {editing ? (
                        <>
                          <select
                            className="select select--sm"
                            value={editMode}
                            onChange={(e) => setEditMode(e.target.value as 'auto' | 'manual')}
                          >
                            <option value="auto">AUTO</option>
                            <option value="manual">MANUAL</option>
                          </select>
                          {editMode === 'manual' && (
                            <input
                              className="input input--sm ram-control__input"
                              type="number"
                              min={MIN_MB}
                              max={MAX_MB}
                              step={512}
                              value={editMb}
                              onChange={(e) => setEditMb(Number(e.target.value) || MIN_MB)}
                              style={{ width: 110 }}
                            />
                          )}
                          <button
                            type="button"
                            className="button button--primary button--sm"
                            onClick={() => saveInstance(i)}
                            disabled={savingInstance}
                          >
                            {savingInstance ? '…' : 'OK'}
                          </button>
                          <button
                            type="button"
                            className="button button--ghost button--sm"
                            onClick={() => setEditId(null)}
                          >
                            Отмена
                          </button>
                        </>
                      ) : (
                        <button
                          type="button"
                          className="button button--ghost button--sm"
                          onClick={() => startEdit(i)}
                        >
                          Изменить
                        </button>
                      )}
                    </div>
                    {editing && editMode === 'manual' && ramWarning(editMb, totalMb) && (
                      <div className="user-row__warn">{ramWarning(editMb, totalMb)}</div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
