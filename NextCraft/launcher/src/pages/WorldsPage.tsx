import { useCallback, useEffect, useMemo, useState } from 'react';
import { IconPlay, IconRefresh } from '../components/Icons';
import Modal from '../components/Modal';
import { toastError, toastOk } from '../components/Toast';
import {
  backupWorld,
  checkWorld,
  createWorld,
  deleteWorld,
  deleteWorldBackup,
  gameStatus,
  launchGame,
  listInstances,
  listWorlds,
  openWorldFolder,
  renameWorld,
  restoreWorldBackup,
  worldBackups,
  worldCover,
} from '../api';
import type { DiagnosticsReport, GameStatus, Instance, WorldBackup, WorldInfo } from '../types';
import LaunchTimer from '../components/LaunchTimer';

// ---------------------------------------------------------------------------
// Formatting helpers
// ---------------------------------------------------------------------------

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 100 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

export function formatDuration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined) return 'Нет данных';
  if (seconds < 60) return `${seconds} сек`;
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (hours > 0) return `${hours} ч ${minutes} мин`;
  return `${minutes} мин`;
}

function formatDate(iso: string | null | undefined): string {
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

const LOADER_LABELS: Record<string, string> = {
  vanilla: 'Vanilla',
  fabric: 'Fabric',
  neoforge: 'NeoForge',
};

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

interface Props {
  onNavigate: (view: 'manage' | 'new', instance?: Instance | null) => void;
}

type WorldKind = 'all' | 'vanilla' | 'modded';

const KIND_TABS: { id: WorldKind; label: string }[] = [
  { id: 'all', label: 'Все миры' },
  { id: 'vanilla', label: 'Vanilla' },
  { id: 'modded', label: 'Modded' },
];

export default function WorldsPage({ onNavigate }: Props) {
  const [worlds, setWorlds] = useState<WorldInfo[] | null>(null);
  const [instances, setInstances] = useState<Map<string, Instance>>(new Map());
  const [statuses, setStatuses] = useState<Map<string, GameStatus>>(new Map());
  const [filter, setFilter] = useState('');
  const [kind, setKind] = useState<WorldKind>('all');
  const [detail, setDetail] = useState<WorldInfo | null>(null);
  const [covers, setCovers] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [showCreate, setShowCreate] = useState(false);
  const [launchT0s, setLaunchT0s] = useState<Record<string, number>>({});

  // Probe running state + launch timer for instances that own worlds.
  const pollStatuses = useCallback(async (list: WorldInfo[]) => {
    const ids = [...new Set(list.map((w) => w.instance_id))];
    const map = new Map<string, GameStatus>();
    await Promise.all(
      ids.map(async (id) => {
        try {
          const s = await gameStatus(id);
          if (s) map.set(id, s);
        } catch {
          /* ignore */
        }
      }),
    );
    setStatuses(map);
  }, []);

  const refresh = useCallback(async () => {
    try {
      const [list, inst] = await Promise.all([
        listWorlds(),
        listInstances(),
      ]);
      setWorlds(list);
      setInstances(new Map(inst.map((i) => [i.id, i])));
      await pollStatuses(list);
      // Covers for visible worlds (icon.png → data URL).
      const coverEntries = await Promise.all(
        list.map(async (w) => {
          try {
            const url = await worldCover(w.instance_id, w.world);
            return url ? ([`${w.instance_id}/${w.world}`, url] as const) : null;
          } catch {
            return null;
          }
        }),
      );
      setCovers(Object.fromEntries(coverEntries.filter((e): e is NonNullable<typeof e> => e !== null)));
    } catch (err) {
      toastError(String(err));
      setWorlds([]);
    }
  }, [pollStatuses]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  useEffect(() => {
    if (!worlds?.length) return;
    const t = window.setInterval(() => pollStatuses(worlds), 2000);
    return () => window.clearInterval(t);
  }, [worlds, pollStatuses]);

  const runningIds = useMemo(
    () => new Set([...statuses].filter(([, s]) => s.running).map(([id]) => id)),
    [statuses],
  );

  const filtered = useMemo(() => {
    let list = worlds ?? [];
    if (kind === 'vanilla') {
      list = list.filter((w) => !w.loader_type || w.loader_type === 'vanilla');
    } else if (kind === 'modded') {
      list = list.filter((w) => w.loader_type === 'fabric' || w.loader_type === 'neoforge');

    }
    const q = filter.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (w) =>
        w.display_name.toLowerCase().includes(q) ||
        w.profile_name.toLowerCase().includes(q) ||
        (w.minecraft_version ?? '').includes(q),
    );
  }, [worlds, filter, kind]);


  const key = (w: WorldInfo) => `${w.instance_id}/${w.world}`;

  const act = async (id: string, fn: () => Promise<unknown>, okMsg: string) => {
    setBusy(id);
    try {
      await fn();
      toastOk(okMsg);
      await refresh();
      if (detail) {
        const updated = (await listWorlds()).find((w) => key(w) === key(detail));
        setDetail(updated ?? null);
      }
    } catch (err) {
      toastError(String(err));
    } finally {
      setBusy(null);
    }
  };

  const handlePlay = (w: WorldInfo) => {
    const instance = instances.get(w.instance_id);
    if (!instance || instance.status !== 'installed') {
      onNavigate('manage', instance ?? null);
      return;
    }
    setLaunchT0s((m) => ({ ...m, [key(w)]: Date.now() }));
    act(
      key(w),
      async () => {
        await launchGame(w.instance_id);
      },
      `Запуск «${w.display_name}» в ${w.profile_name}`,
    );
  };

  const handleRename = (w: WorldInfo) => {
    const next = window.prompt('Новое отображаемое имя мира:', w.display_name);
    if (next === null || next.trim() === '' || next.trim() === w.display_name) return;
    act(key(w), () => renameWorld(w.instance_id, w.world, next), 'Имя обновлено');
  };

  const handleBackup = (w: WorldInfo) => {
    act(key(w), () => backupWorld(w.instance_id, w.world), `Резервная копия «${w.display_name}» создана`);
  };

  const handleDelete = (w: WorldInfo) => {
    if (runningIds.has(w.instance_id)) {
      toastError('Мир используется запущенной игрой');
      return;
    }
    if (!window.confirm(`Удалить мир «${w.display_name}»? Перед удалением будет создана резервная копия.`)) {
      return;
    }
    act(key(w), () => deleteWorld(w.instance_id, w.world), `Мир «${w.display_name}» удалён (копия сохранена)`);
  };

  return (
    <div className="page page--wide">
      <header className="page-header page-header--worlds">
        <div>
          <h1>Библиотека миров</h1>
          <p>
            Единая библиотека сохранений: Vanilla и Modded.
            У каждого мира видно, в какой конфигурации и каким движком он запускается.
          </p>
        </div>
        <div className="page-header__actions">
          <input
            className="input"
            style={{ width: '220px' }}
            placeholder="Поиск мира или конфигурации…"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
          <button type="button" className="button button--primary" onClick={() => setShowCreate(true)}>
            + Создать мир
          </button>
          <button type="button" className="button button--ghost" onClick={refresh}>
            <IconRefresh size={15} /> Обновить
          </button>
        </div>
      </header>

      <div className="tabs" role="tablist" style={{ marginBottom: 16 }}>
        {KIND_TABS.map((t) => (
          <button
            key={t.id}
            type="button"
            role="tab"
            aria-selected={kind === t.id}
            className={`tab ${kind === t.id ? 'tab--active' : ''}`}
            onClick={() => setKind(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {worlds === null ? (
        <div className="grid-skel">
          {[0, 1, 2].map((i) => (
            <div key={i} className="skeleton" style={{ height: '150px' }} />
          ))}
        </div>
      ) : filtered.length === 0 ? (
        <div className="empty">
          <img className="empty-state__art" src="/art/empty.svg" alt="" />
          <div className="empty__title">
            {worlds.length === 0
              ? 'Миров пока нет'
              : 'Ничего не найдено'}
          </div>
          <div className="empty__text">
            {worlds.length === 0
              ? 'Запустите Minecraft и создайте мир — он появится здесь автоматически.'
              : 'Попробуйте изменить фильтр или поисковый запрос.'}
          </div>
          {worlds.length === 0 && (
            <button
              type="button"
              className="button button--primary"
              onClick={() => onNavigate('new')}
            >
              К конфигурациям
            </button>
          )}
        </div>
      ) : (
        <div className="world-grid">
          {filtered.map((w) => {
            const k = key(w);
            const running = runningIds.has(w.instance_id);
            const cover = covers[k];
            const instance = instances.get(w.instance_id);
            return (
              <article key={k} className="world-card">
                <div
                  className="world-card__cover"
                  style={cover ? { backgroundImage: `url(${cover})` } : undefined}
                >
                  {!cover && <span className="world-card__cover-glyph">◈</span>}
                  {running && <span className="badge badge--running world-card__running">Запущена</span>}
                </div>
                <div className="world-card__body">
                  <div className="world-card__title">{w.display_name}</div>
                  <div className="world-card__meta">
                    {w.profile_name}
                    {w.minecraft_version ? ` · MC ${w.minecraft_version}` : ''}
                    {w.loader_type && w.loader_type !== 'vanilla'
                      ? ` · ${LOADER_LABELS[w.loader_type] ?? w.loader_type}`
                      : ''}
                  </div>
                  <div className="world-card__stats">
                    <span title="Размер мира">{formatBytes(w.size.total_bytes)}</span>
                    <span title="Время игры (stats)">{formatDuration(w.play_time_seconds)}</span>
                    <span title="Последнее сохранение">{formatDate(w.last_saved_at)}</span>
                  </div>
                  <div className="world-card__actions">
                    <LaunchTimer status={statuses.get(w.instance_id) ?? null} sinceMs={launchT0s[k] ?? null} />
                    <button
                      type="button"
                      className="button button--primary button--sm"
                      disabled={busy === k || running || instance?.status !== 'installed'}
                      onClick={() => handlePlay(w)}
                    >
                      <IconPlay size={13} /> Играть
                    </button>
                    <button
                      type="button"
                      className="button button--ghost button--sm"
                      onClick={() => setDetail(w)}
                    >
                      ⋯
                    </button>
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {showCreate && (
        <CreateWorldModal
          instances={[...instances.values()]}
          busy={busy === 'create-world'}
          onClose={() => setShowCreate(false)}
          onCreated={() => {
            setShowCreate(false);
            refresh();
          }}
        />
      )}

      {detail && (
        <WorldDetailModal
          world={detail}
          instance={instances.get(detail.instance_id)}
          running={runningIds.has(detail.instance_id)}
          busy={busy === key(detail)}
          onClose={() => setDetail(null)}
          onRename={() => handleRename(detail)}
          onBackup={() => handleBackup(detail)}
          onDelete={() => {
            setDetail(null);
            handleDelete(detail);
          }}
          onPlay={() => handlePlay(detail)}
          onOpenProfile={() => {
            const inst = instances.get(detail.instance_id);
            setDetail(null);
            onNavigate('manage', inst ?? null);
          }}
          onChanged={refresh}
        />
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Detail modal
// ---------------------------------------------------------------------------

interface DetailProps {
  world: WorldInfo;
  instance?: Instance;
  running: boolean;
  busy: boolean;
  onClose: () => void;
  onRename: () => void;
  onBackup: () => void;
  onDelete: () => void;
  onPlay: () => void;
  onOpenProfile: () => void;
  onChanged: () => void;
}

function WorldDetailModal({
  world,
  instance,
  running,
  busy,
  onClose,
  onRename,
  onBackup,
  onDelete,
  onPlay,
  onOpenProfile,
  onChanged,
}: DetailProps) {
  const [backups, setBackups] = useState<WorldBackup[] | null>(null);
  const [backupBusy, setBackupBusy] = useState<string | null>(null);
  const [check, setCheck] = useState<DiagnosticsReport | null>(null);
  const [checking, setChecking] = useState(false);

  const runCheck = async () => {
    setChecking(true);
    try {
      setCheck(await checkWorld(world.instance_id, world.world));
    } catch (err) {
      toastError(String(err));
    } finally {
      setChecking(false);
    }
  };

  const loadBackups = useCallback(() => {
    worldBackups(world.instance_id, world.world)
      .then(setBackups)
      .catch(() => setBackups([]));
  }, [world.instance_id, world.world]);

  useEffect(loadBackups, [loadBackups]);

  const restore = async (fileName: string) => {
    if (!window.confirm(`Восстановить мир из копии ${fileName}?\nТекущее состояние будет сохранено рядом (pre-restore).`)) {
      return;
    }
    setBackupBusy(fileName);
    try {
      await restoreWorldBackup(world.instance_id, world.world, fileName);
      toastOk('Мир восстановлен');
      loadBackups();
      onChanged();
    } catch (err) {
      toastError(String(err));
    } finally {
      setBackupBusy(null);
    }
  };

  const removeBackup = async (fileName: string) => {
    if (!window.confirm(`Удалить резервную копию ${fileName}?`)) return;
    setBackupBusy(fileName);
    try {
      await deleteWorldBackup(world.instance_id, world.world, fileName);
      toastOk('Копия удалена');
      loadBackups();
    } catch (err) {
      toastError(String(err));
    } finally {
      setBackupBusy(null);
    }
  };

  const sizeRows: Array<[string, number]> = [
    ['region/', world.size.region_bytes],
    ['playerdata/', world.size.playerdata_bytes],
    ['data/', world.size.data_bytes],
    ['DIM-1 (Незер)/', world.size.nether_bytes],
    ['DIM1 (Край)/', world.size.end_bytes],
    ['Прочее', world.size.other_bytes],
  ];

  return (
    <Modal title={world.display_name} onClose={onClose}>
      <div className="detail">
        <div className="detail__grid">
          <div>
            <div className="detail__label">Конфигурация</div>
            <div>{world.profile_name}</div>
          </div>
          <div>
            <div className="detail__label">Версия Minecraft</div>
            <div className="mono">{world.minecraft_version ?? '—'}</div>
          </div>
          <div>
            <div className="detail__label">Загрузчик</div>
            <div>{LOADER_LABELS[world.loader_type ?? ''] ?? world.loader_type ?? '—'}</div>
          </div>
          <div>
            <div className="detail__label">Папка мира</div>
            <div className="mono detail__path" title={world.path}>
              {world.world}
            </div>
          </div>
          <div>
            <div className="detail__label">Создан</div>
            <div>{formatDate(world.created_at)}</div>
          </div>
          <div>
            <div className="detail__label">Последнее сохранение</div>
            <div>{formatDate(world.last_saved_at)}</div>
          </div>
          <div>
            <div className="detail__label">Время игры (stats/*.json)</div>
            <div>{formatDuration(world.play_time_seconds)}</div>
          </div>
          <div>
            <div className="detail__label">Файлов / регионов / измерений</div>
            <div>
              {world.file_count} / {world.region_count} / {world.dimension_count}
            </div>
          </div>
        </div>

        <h3 className="detail__h">Размер на диске — {formatBytes(world.size.total_bytes)}</h3>
        <div className="size-bars">
          {sizeRows.map(([label, bytes]) => (
            <div key={label} className="size-bars__row">
              <span className="size-bars__label mono">{label}</span>
              <div className="size-bars__track">
                <div
                  className="size-bars__fill"
                  style={{
                    width: `${world.size.total_bytes > 0 ? Math.max(1, (bytes / world.size.total_bytes) * 100) : 0}%`,
                  }}
                />
              </div>
              <span className="size-bars__value">{formatBytes(bytes)}</span>
            </div>
          ))}
        </div>

        <h3 className="detail__h">Проверка мира</h3>
        {!check && (
          <button
            type="button"
            className="button button--ghost button--sm"
            onClick={runCheck}
            disabled={checking}
          >
            {checking ? 'Проверка…' : 'Проверить целостность'}
          </button>
        )}
        {check && (
          <div className="diag-report" style={{ marginTop: 8 }}>
            <div className="diag-report__summary">
              <span className="badge badge--ok">{check.ok} ok</span>
              <span className="badge badge--warn">{check.warnings} предупр.</span>
              <span className="badge badge--danger">{check.errors} ошибок</span>
            </div>
            <div className="diag-report__items">
              {check.items.map((item, i) => (
                <div key={i} className="diag-item">
                  <div className="diag-item__status">
                    <span
                      className={`badge ${
                        item.status === 'ok'
                          ? 'badge--ok'
                          : item.status === 'warn'
                            ? 'badge--warn'
                            : item.status === 'error'
                              ? 'badge--danger'
                              : 'badge--status'
                      }`}
                    >
                      {item.status}
                    </span>
                  </div>
                  <div className="diag-item__name">{item.name}</div>
                  <div className="diag-item__detail muted">{item.detail}</div>
                </div>
              ))}
            </div>
            <p className="muted" style={{ marginTop: 8, fontSize: '0.875rem' }}>
              Проверка структурная: level.dat, region-файлы, playerdata, stats.
              Содержимое чанков не распаковывается.
            </p>
          </div>
        )}

        <h3 className="detail__h">Резервные копии</h3>
        {backups === null ? (
          <div className="muted">Загрузка…</div>
        ) : backups.length === 0 ? (
          <div className="muted">Копий пока нет — создайте первую кнопкой «Бэкап».</div>
        ) : (
          <ul className="backup-list">
            {backups.map((b) => (
              <li key={b.file_name} className="backup-list__item">
                <div>
                  <div className="mono">{b.file_name}</div>
                  <div className="muted">
                    {formatBytes(b.size_bytes)} · {formatDate(b.created_at)}
                  </div>
                </div>
                <div className="backup-list__actions">
                  <button
                    type="button"
                    className="button button--ghost button--sm"
                    disabled={backupBusy === b.file_name || running}
                    onClick={() => restore(b.file_name)}
                  >
                    Восстановить
                  </button>
                  <button
                    type="button"
                    className="button button--ghost button--sm button--danger-text"
                    disabled={backupBusy === b.file_name}
                    onClick={() => removeBackup(b.file_name)}
                  >
                    Удалить
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}

        <div className="detail__actions">
          <button
            type="button"
            className="button button--primary"
            disabled={busy || running || instance?.status !== 'installed'}
            onClick={onPlay}
          >
            <IconPlay size={14} /> Играть
          </button>
          <button type="button" className="button button--ghost" onClick={onRename} disabled={busy}>
            Переименовать
          </button>
          <button type="button" className="button button--ghost" onClick={onBackup} disabled={busy || running}>
            Создать бэкап
          </button>
          <button
            type="button"
            className="button button--ghost"
            onClick={() => {
              onClose();
              act_open_folder(world);
            }}
          >
            Папка
          </button>
          {instance && (
            <button type="button" className="button button--ghost" onClick={onOpenProfile}>
              Конфигурация: {instance.name}
            </button>
          )}
          <button
            type="button"
            className="button button--danger"
            disabled={busy || running}
            onClick={onDelete}
          >
            Удалить мир
          </button>
        </div>
        {running && <div className="muted" style={{ marginTop: 8 }}>Игра запущена — опасные операции заблокированы.</div>}
      </div>
    </Modal>
  );
}

function act_open_folder(world: WorldInfo) {
  openWorldFolder(world.instance_id, world.world)
    .then(() => toastOk('Папка мира открыта'))
    .catch((err) => toastError(String(err)));
}

// ---------------------------------------------------------------------------
// Create world modal
// ---------------------------------------------------------------------------

interface CreateWorldProps {
  instances: Instance[];
  busy: boolean;
  onClose: () => void;
  onCreated: () => void;
}

function CreateWorldModal({ instances, busy, onClose, onCreated }: CreateWorldProps) {
  const mcInstances = instances.filter(
    (i) => i.game_type === 'minecraft_original' && i.status === 'installed',
  );
  const [instanceId, setInstanceId] = useState(mcInstances[0]?.id ?? '');
  const [name, setName] = useState('Новый мир');
  const [seed, setSeed] = useState('');
  const [gameMode, setGameMode] = useState('survival');
  const [difficulty, setDifficulty] = useState('normal');
  const [enableCheats, setEnableCheats] = useState(false);
  const [generateStructures, setGenerateStructures] = useState(true);
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleCreate = async () => {
    if (!instanceId) {
      setError('Выберите конфигурацию');
      return;
    }
    if (!name.trim()) {
      setError('Введите название мира');
      return;
    }
    setCreating(true);
    setError(null);
    try {
      await createWorld({
        instanceId,
        name: name.trim(),
        seed: seed.trim() || null,
        gameMode,
        difficulty,
        enableCheats,
        generateStructures,
      });
      toastOk('Мир создан - он появится в списке миров Minecraft');
      onCreated();
    } catch (err) {
      setError(String(err));
      toastError(String(err));
    } finally {
      setCreating(false);
    }
  };

  return (
    <Modal title="Создать мир" onClose={() => !creating && onClose()}>
      <p className="muted">
        Мир будет создан заранее с выбранными настройками. Зайдя в Minecraft, вы просто
        выберете его в списке миров — генерация начнётся сразу с этими параметрами.
      </p>
      <div className="field">
        <label>Конфигурация</label>
        <select className="select" value={instanceId} onChange={(e) => setInstanceId(e.target.value)}>
          {mcInstances.length === 0 && <option value="">Нет установленных конфигураций</option>}
          {mcInstances.map((i) => (
            <option key={i.id} value={i.id}>
              {i.name} (MC {i.minecraft_version ?? '?'} · {i.loader_type ?? 'vanilla'})
            </option>
          ))}
        </select>
      </div>
      <div className="field">
        <label>Название мира</label>
        <input className="input" value={name} onChange={(e) => setName(e.target.value)} maxLength={64} autoFocus />
      </div>
      <div className="field">
        <label>Сид (необязательно)</label>
        <input className="input" value={seed} onChange={(e) => setSeed(e.target.value)} placeholder="Оставьте пустым для случайного" />
      </div>
      <div className="field">
        <label>Режим игры</label>
        <select className="select" value={gameMode} onChange={(e) => setGameMode(e.target.value)}>
          <option value="survival">Выживание</option>
          <option value="creative">Творческий</option>
          <option value="adventure">Приключение</option>
          <option value="spectator">Наблюдатель</option>
        </select>
      </div>
      <div className="field">
        <label>Сложность</label>
        <select className="select" value={difficulty} onChange={(e) => setDifficulty(e.target.value)}>
          <option value="peaceful">Мирная</option>
          <option value="easy">Лёгкая</option>
          <option value="normal">Обычная</option>
          <option value="hard">Сложная</option>
        </select>
      </div>
      <div className="field">
        <label>
          <input type="checkbox" checked={enableCheats} onChange={(e) => setEnableCheats(e.target.checked)} /> Включить читы
        </label>
      </div>
      <div className="field">
        <label>
          <input type="checkbox" checked={generateStructures} onChange={(e) => setGenerateStructures(e.target.checked)} /> Генерировать структуры (деревни, крепости)
        </label>
      </div>
      {error && <p className="notice notice--error">{error}</p>}
      <div className="modal__footer">
        <button type="button" className="button button--ghost" onClick={onClose} disabled={creating}>
          Отмена
        </button>
        <button
          type="button"
          className="button button--primary"
          onClick={handleCreate}
          disabled={creating || busy || !instanceId}
        >
          {creating ? 'Создание…' : 'Создать мир'}
        </button>
      </div>
    </Modal>
  );
}
