import { useCallback, useEffect, useRef, useState } from 'react';
import EmptyState from '../components/EmptyState';
import SectionCard from '../components/SectionCard';
import Modal from '../components/Modal';
import {
  createEngineWorld,
  deleteEngineWorld,
  engineGameStatus,
  engineStatus,
  gameStats,
  launchEngineWorld,
  listEngineWorlds,
  openEngineLog,
  stopEngineGame,
} from '../api';
import type {
  CreateEngineWorldInput,
  EngineGameStatus,
  EngineStatus,
  EngineWorld,
  GameStats,
} from '../types';

function formatBytes(bytes?: number): string {
  if (!bytes) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB'];
  let v = bytes / 1024;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u += 1;
  }
  return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[u]}`;
}

function formatPlay(seconds?: number): string {
  if (!seconds) return '—';
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  return h > 0 ? `${h} ч ${m} мин` : `${m} мин`;
}

function formatCreated(raw?: string): string {
  if (!raw) return '—';
  const secs = raw.startsWith('unix:') ? Number(raw.slice(5)) : NaN;
  if (!Number.isFinite(secs) || secs <= 0) return raw;
  return new Date(secs * 1000).toLocaleDateString('ru-RU', {
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
  });
}

const FEATURES = [
  ['Воксельный мир', 'Мир из блоков, который подгружается чанками по мере движения.'],
  ['Rust и wgpu', 'Движок написан с нуля на Rust и рисует графику через wgpu.'],
  ['Быстрая генерация', 'Чанки создаются в несколько потоков, соседние грани объединяются.'],
  ['Свои сохранения', 'Миры хранятся в собственном формате, отдельно от миров Minecraft.'],
];

const RENDER_DISTANCES = [4, 6, 8, 10, 12, 16];
const BACKENDS = [
  { value: 'auto', label: 'Авто (Vulkan приоритетно)' },
  { value: 'vulkan', label: 'Vulkan' },
  { value: 'dx12', label: 'DirectX 12' },
  { value: 'gl', label: 'OpenGL' },
];

export default function EnginePage() {
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [worlds, setWorlds] = useState<EngineWorld[]>([]);
  const [stats, setStats] = useState<GameStats | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [showCreate, setShowCreate] = useState(false);
  const [name, setName] = useState('');
  const [seed, setSeed] = useState('');
  const [renderDistance, setRenderDistance] = useState(8);
  const [backend, setBackend] = useState('auto');
  const [creating, setCreating] = useState(false);

  const [running, setRunning] = useState<Record<string, EngineGameStatus>>({});
  const [launchBusy, setLaunchBusy] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<EngineWorld | null>(null);
  const [confirmName, setConfirmName] = useState('');
  const [deleting, setDeleting] = useState(false);
  const pollRef = useRef<number | null>(null);

  const refresh = useCallback(() => {
    listEngineWorlds()
      .then((list) => {
        setWorlds(list);
        // Подхватываем процессы, запущенные в предыдущей сессии страницы.
        list.forEach((world) => {
          engineGameStatus(world.name)
            .then((s) => {
              if (s.running) {
                setRunning((prev) => ({ ...prev, [world.name]: s }));
              }
            })
            .catch(() => {});
        });
      })
      .catch((err) => setError(String(err)))
      .finally(() => setLoading(false));
  }, []);

  useEffect(() => {
    engineStatus().then(setStatus).catch(() => setStatus(null));
    gameStats().then(setStats).catch(() => setStats(null));
    refresh();
  }, [refresh]);

  // Poll running engine processes.
  useEffect(() => {
    const names = Object.keys(running).filter((n) => running[n]?.running);
    if (names.length === 0) return;
    pollRef.current = window.setInterval(() => {
      names.forEach((world) => {
        engineGameStatus(world)
          .then((s) => {
            setRunning((prev) => ({ ...prev, [world]: s }));
            if (!s.running) refresh();
          })
          .catch(() => {});
      });
    }, 1500);
    return () => {
      if (pollRef.current !== null) window.clearInterval(pollRef.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [JSON.stringify(Object.keys(running))]);

  const handleCreate = async () => {
    setCreating(true);
    setError(null);
    setNotice(null);
    try {
      const input: CreateEngineWorldInput = {
        name: name.trim(),
        seed: seed.trim() || null,
        renderDistance,
        backend: backend === 'auto' ? null : backend,
      };
      const world = await createEngineWorld(input);
      setNotice(`Мир «${world.name}» создан (seed ${world.seed}).`);
      setName('');
      setSeed('');
      setShowCreate(false);
      refresh();
    } catch (err) {
      setError(String(err));
    } finally {
      setCreating(false);
    }
  };

  const handlePlay = async (world: EngineWorld) => {
    setLaunchBusy(world.name);
    setError(null);
    setNotice(null);
    try {
      const rd = world.renderDistance ?? renderDistance;
      const be = world.backend ?? (backend === 'auto' ? null : backend);
      await launchEngineWorld(world.name, rd, be);
      const s = await engineGameStatus(world.name);
      setRunning((prev) => ({ ...prev, [world.name]: s }));
      setNotice(`NextCraft Engine запущен: «${world.name}» (PID ${s.pid}).`);
    } catch (err) {
      setError(String(err));
    } finally {
      setLaunchBusy(null);
    }
  };

  const handleStop = async (world: string) => {
    try {
      await stopEngineGame(world);
      const s = await engineGameStatus(world);
      setRunning((prev) => ({ ...prev, [world]: s }));
    } catch (err) {
      setError(String(err));
    }
  };

  const handleOpenLog = async (world: string) => {
    try {
      await openEngineLog(world);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleDelete = async () => {
    if (!deleteTarget) return;
    setDeleting(true);
    setError(null);
    try {
      await deleteEngineWorld(deleteTarget.name, confirmName);
      setDeleteTarget(null);
      setConfirmName('');
      refresh();
    } catch (err) {
      setError(String(err));
    } finally {
      setDeleting(false);
    }
  };

  const exeMissing = status !== null && !status.exeFound;

  return (
    <div className="page">
      <header className="page-header page-header--engine">
        <div>
          <h1>NextCraft Engine</h1>
          <p className="muted">
            Собственный voxel-движок NextCraft. Работает как гость — без Microsoft-авторизации.
          </p>
        </div>
        <div className="page-header__actions">
          <span className="badge badge--warn">В разработке</span>
          <button
            type="button"
            className="button button--primary"
            onClick={() => setShowCreate((v) => !v)}
          >
            {showCreate ? 'Скрыть форму' : 'Новый мир'}
          </button>
        </div>
      </header>

      <SectionCard title="Что это и для чего">
        <p className="muted">
          NextCraft Engine — это отдельная воксельная игра, а не Minecraft. Он нужен, чтобы проверять свои идеи по
          производительности и графике без ограничений Java-версии. Работает без учётной записи Microsoft и без
          интернета.
        </p>
      </SectionCard>

      <div className="card-grid engine-features">
        {FEATURES.map(([title, text]) => (
          <article key={title} className="instance-card">
            <h3>{title}</h3>
            <p className="muted">{text}</p>
          </article>
        ))}
      </div>

      {exeMissing && (
        <div className="notice notice--error">
          <strong>Компонент NextCraft Engine не найден.</strong>
          <p className="muted" style={{ margin: '6px 0 0' }}>
            Движок не был установлен вместе с лаунчером. Переустановите NextCraft
            Launcher или поместите <span className="mono">nextcraft-engine.exe</span> в{' '}
            <span className="mono">engine/bin/</span> рядом с лаунчером либо в{' '}
            <span className="mono">data/engine/bin/</span>.
          </p>
          {status && status.searchedPaths.length > 0 && (
            <details style={{ marginTop: '6px' }}>
              <summary className="muted">Проверенные пути ({status.searchedPaths.length})</summary>
              <ul className="mono muted" style={{ margin: '6px 0 0', paddingLeft: '1.2rem' }}>
                {status.searchedPaths.map((p) => (
                  <li key={p}>{p}</li>
                ))}
              </ul>
            </details>
          )}
        </div>
      )}
      {status?.exeFound && (
        <p className="muted mono" style={{ marginTop: '-0.5rem' }}>
          Engine: {status.exePath}
        </p>
      )}

      {error && <div className="notice notice--error">{error}</div>}
      {notice && <div className="notice notice--ok">{notice}</div>}

      {showCreate && (
        <div className="panel form" style={{ marginBottom: '1rem' }}>
          <div className="field">
            <label htmlFor="world-name">Название мира</label>
            <input
              id="world-name"
              className="input"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Например, Survival"
              autoFocus
            />
          </div>
          <div className="field">
            <label htmlFor="world-seed">Seed (необязательно)</label>
            <input
              id="world-seed"
              className="input mono"
              value={seed}
              onChange={(e) => setSeed(e.target.value)}
              placeholder="Пусто — случайный"
            />
          </div>
          <div className="field">
            <label htmlFor="world-rd">Дальность прорисовки</label>
            <select
              id="world-rd"
              className="select"
              value={renderDistance}
              onChange={(e) => setRenderDistance(Number(e.target.value))}
            >
              {RENDER_DISTANCES.map((n) => (
                <option key={n} value={n}>
                  {n} чанков
                </option>
              ))}
            </select>
          </div>
          <div className="field">
            <label htmlFor="world-backend">Графический backend</label>
            <select
              id="world-backend"
              className="select"
              value={backend}
              onChange={(e) => setBackend(e.target.value)}
            >
              {BACKENDS.map((b) => (
                <option key={b.value} value={b.value}>
                  {b.label}
                </option>
              ))}
            </select>
          </div>
          <div className="form__footer">
            <button
              type="button"
              className="button button--primary"
              onClick={handleCreate}
              disabled={creating || name.trim().length === 0}
            >
              {creating ? 'Создание…' : 'Создать мир'}
            </button>
          </div>
        </div>
      )}

      {loading ? (
        <EmptyState title="Загрузка миров…" description="Читаем data/engine/worlds." />
      ) : worlds.length === 0 ? (
        <EmptyState
          title="Миров пока нет"
          description="Создайте первый мир NextCraft Engine — генерация ландшафта происходит при запуске."
          actionLabel="Новый мир"
          onAction={() => setShowCreate(true)}
        />
      ) : (
        <div className="card-grid">
          {worlds.map((world) => {
            const st = running[world.name];
            const isRunning = st?.running === true;
            return (
              <article key={world.name} className="instance-card">
                <div className="instance-card__top">
                  <div>
                    <h3>{world.name}</h3>
                    <p className="muted">
                      seed {world.seed}
                      {world.renderDistance ? ` · ${world.renderDistance} чанков` : ''}
                      {world.backend ? ` · ${world.backend}` : ''}
                    </p>
                  </div>
                  <div className="instance-card__badges">
                    <span className="badge badge--engine">NextCraft Engine</span>
                    {isRunning && <span className="badge badge--status">Запущен</span>}
                  </div>
                </div>
                <div className="instance-card__meta mono">
                  {formatBytes(world.sizeBytes)} · {world.savedChunks} чанков ·
                  создан {formatCreated(world.createdAt)}
                  {world.hasPlayerState ? ' · позиция игрока сохранена' : ''}
                </div>
                <div className="instance-card__meta">
                  Время игры (все сессии):{' '}
                  {formatPlay(
                    stats?.by_ref.find((r: { ref_id: string; play_seconds: number }) => r.ref_id === world.name)?.play_seconds,
                  )}
                </div>
                <div className="instance-card__actions">
                  {isRunning ? (
                    <>
                      <span className="badge badge--ok">Игра запущена</span>
                      <span className="mono muted">PID {st?.pid}</span>
                      <button
                        type="button"
                        className="button button--ghost"
                        onClick={() => handleStop(world.name)}
                      >
                        Закрыть игру
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      className="button button--primary"
                      onClick={() => handlePlay(world)}
                      disabled={exeMissing || launchBusy === world.name}
                    >
                      {launchBusy === world.name ? 'Запуск…' : 'Играть'}
                    </button>
                  )}
                  <button
                    type="button"
                    className="button button--ghost"
                    onClick={() => handleOpenLog(world.name)}
                  >
                    Лог
                  </button>
                </div>
                <div className="instance-card__actions instance-card__actions--secondary">
                  <button
                    type="button"
                    className="button button--danger button--sm"
                    onClick={() => {
                      setDeleteTarget(world);
                      setConfirmName('');
                    }}
                  >
                    Удалить
                  </button>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {deleteTarget && (
        <Modal title="Удалить мир" onClose={() => setDeleteTarget(null)}>
          <p>
            Мир и все его сохранения будут удалены безвозвратно:{' '}
            <span className="mono">{deleteTarget.name}</span>
          </p>
          <div className="field">
            <label htmlFor="world-delete-confirm">Введите название для подтверждения</label>
            <input
              id="world-delete-confirm"
              className="input"
              value={confirmName}
              onChange={(e) => setConfirmName(e.target.value)}
              placeholder={deleteTarget.name}
              autoFocus
            />
          </div>
          {error && <p className="notice notice--error">{error}</p>}
          <div className="modal__footer">
            <button
              type="button"
              className="button button--ghost"
              onClick={() => setDeleteTarget(null)}
              disabled={deleting}
            >
              Отмена
            </button>
            <button
              type="button"
              className="button button--danger"
              onClick={handleDelete}
              disabled={deleting || confirmName.trim() !== deleteTarget.name}
            >
              {deleting ? 'Удаление…' : 'Удалить'}
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}
