import { useEffect, useMemo, useRef, useState } from 'react';
import EmptyState from '../components/EmptyState';
import InstanceCard from '../components/InstanceCard';
import Modal from '../components/Modal';
import {
  deleteInstance,
  duplicateInstance,
  launchGame,
  listInstances,
  renameInstance,
  createEngineWorld,
  deleteEngineWorld,
  engineGameStatus,
  engineStatus,
  launchEngineWorld,
  listEngineWorlds,
  stopEngineGame,
  openEngineLog,
} from '../api';
import type { Instance, View, EngineWorld, CreateEngineWorldInput, EngineGameStatus, EngineStatus } from '../types';

interface Props {
  onNavigate: (view: View, instance?: Instance | null) => void;
}

type GamesTab = 'all' | 'minecraft' | 'modded' | 'engine';

const TABS: { id: GamesTab; label: string }[] = [
  { id: 'all', label: 'Все' },
  { id: 'minecraft', label: 'Minecraft' },
  { id: 'modded', label: 'Modded' },
  { id: 'engine', label: 'NextCraft Engine' },
];

const RENDER_DISTANCES = [4, 6, 8, 10, 12, 16];
const BACKENDS = [
  { value: 'auto', label: 'Авто (Vulkan приоритетно)' },
  { value: 'vulkan', label: 'Vulkan' },
  { value: 'dx12', label: 'DirectX 12' },
  { value: 'gl', label: 'OpenGL' },
];

type ModalState = { kind: 'rename' | 'delete'; instance: Instance } | { kind: 'delete_engine'; world: EngineWorld } | null;

function matchesTab(instance: Instance, tab: GamesTab): boolean {
  if (tab === 'all') return true;
  if (tab === 'engine') return instance.game_type === 'nextcraft_engine';
  if (instance.game_type !== 'minecraft_original') return false;
  if (tab === 'minecraft') return instance.loader_type === 'vanilla';
  if (tab === 'modded') {
    return instance.loader_type === 'fabric' || instance.loader_type === 'neoforge';
  }
  return true;
}

type SortId = 'updated' | 'created' | 'name';

const SORTS: { id: SortId; label: string }[] = [
  { id: 'updated', label: 'По обновлению' },
  { id: 'created', label: 'По созданию' },
  { id: 'name', label: 'По имени' },
];

export default function GamesPage({ onNavigate }: Props) {
  const [instances, setInstances] = useState<Instance[]>([]);
  const [engineWorlds, setEngineWorlds] = useState<EngineWorld[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [modal, setModal] = useState<ModalState>(null);
  const [modalName, setModalName] = useState('');
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const [loaderFilter, setLoaderFilter] = useState('all');
  const [sort, setSort] = useState<SortId>('updated');
  const [tab, setTab] = useState<GamesTab>('all');

  // Engine state
  const [engineStatusInfo, setEngineStatusInfo] = useState<EngineStatus | null>(null);
  const [running, setRunning] = useState<Record<string, EngineGameStatus>>({});
  const [launchBusy, setLaunchBusy] = useState<string | null>(null);
  const pollRef = useRef<number | null>(null);

  // Engine create form
  const [showCreateEngine, setShowCreateEngine] = useState(false);
  const [engineName, setEngineName] = useState('');
  const [engineSeed, setEngineSeed] = useState('');
  const [engineRenderDistance, setEngineRenderDistance] = useState(8);
  const [engineBackend, setEngineBackend] = useState('auto');
  const [creatingEngine, setCreatingEngine] = useState(false);

  const filteredInstances = useMemo(() => {
    const q = search.trim().toLowerCase();
    let list = instances.filter((i) => matchesTab(i, tab));
    if (loaderFilter !== 'all' && tab !== 'engine') {
      if (loaderFilter === 'engine') {
        list = list.filter((i) => i.game_type === 'nextcraft_engine');
      } else {
        list = list.filter(
          (i) => i.game_type === 'minecraft_original' && i.loader_type === loaderFilter,
        );
      }
    }
    if (q) {
      list = list.filter(
        (i) =>
          i.name.toLowerCase().includes(q) ||
          (i.minecraft_version ?? '').toLowerCase().includes(q) ||
          (i.loader_version ?? '').toLowerCase().includes(q),
      );
    }
    const sorted = [...list];
    if (sort === 'name') {
      sorted.sort((a, b) => a.name.localeCompare(b.name, 'ru'));
    } else if (sort === 'created') {
      sorted.sort((a, b) => b.created_at.localeCompare(a.created_at));
    } else {
      sorted.sort((a, b) => b.updated_at.localeCompare(a.updated_at));
    }
    return sorted;
  }, [instances, tab, search, loaderFilter, sort]);

  const filteredEngineWorlds = useMemo(() => {
    if (tab !== 'all' && tab !== 'engine') return [];
    const q = search.trim().toLowerCase();
    if (!q) return engineWorlds;
    return engineWorlds.filter((w) => w.name.toLowerCase().includes(q));
  }, [engineWorlds, search, tab]);

  const refresh = () => {
    listInstances()
      .then(setInstances)
      .catch((err) => setError(String(err)))
      .finally(() => setLoading(false));
    listEngineWorlds()
      .then(setEngineWorlds)
      .catch(() => setEngineWorlds([]));
    engineStatus().then(setEngineStatusInfo).catch(() => setEngineStatusInfo(null));
  };

  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Poll running engine processes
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
  }, [JSON.stringify(Object.keys(running))]);

  const openModal = (kind: 'rename' | 'delete', instance: Instance) => {
    setModal({ kind, instance });
    setModalName(kind === 'rename' ? instance.name : '');
    setActionError(null);
  };

  const closeModal = () => {
    if (busy) return;
    setModal(null);
    setActionError(null);
  };

  const handlePlay = async (instance: Instance) => {
    if (instance.game_type === 'nextcraft_engine') {
      onNavigate('games');
      return;
    }
    setError(null);
    setNotice(null);
    try {
      const info = await launchGame(instance.id);
      setNotice(`Игра запущена: ${instance.name} (PID ${info.pid}).`);
      onNavigate('manage', instance);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleDuplicate = async (instance: Instance) => {
    setError(null);
    try {
      await duplicateInstance({ id: instance.id, new_name: null });
      refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const handleConfirm = async () => {
    if (!modal) return;
    setBusy(true);
    setActionError(null);
    try {
      if (modal.kind === 'rename' && modal.instance) {
        await renameInstance({ id: modal.instance.id, name: modalName });
      } else if (modal.kind === 'delete' && modal.instance) {
        await deleteInstance({ id: modal.instance.id, confirm_name: modalName });
      }
      setModal(null);
      refresh();
    } catch (err) {
      setActionError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const deleteMatches = modal?.kind === 'delete' && modal.instance && modalName.trim() === modal.instance.name;
  const renameValid = modal?.kind === 'rename' && modal.instance && modalName.trim().length > 0;
  const deleteEngineMatches = modal?.kind === 'delete_engine' && modal.world && modalName.trim() === modal.world.name;
  const canConfirm = modal?.kind === 'delete' ? deleteMatches : modal?.kind === 'delete_engine' ? deleteEngineMatches : renameValid;

  // Engine functions
  const handleCreateEngine = async () => {
    setCreatingEngine(true);
    setError(null);
    setNotice(null);
    try {
      const input: CreateEngineWorldInput = {
        name: engineName.trim(),
        seed: engineSeed.trim() || null,
        renderDistance: engineRenderDistance,
        backend: engineBackend === 'auto' ? null : engineBackend,
      };
      const world = await createEngineWorld(input);
      setNotice(`Мир «${world.name}» создан (seed ${world.seed}).`);
      setEngineName('');
      setEngineSeed('');
      setShowCreateEngine(false);
      refresh();
    } catch (err) {
      setError(String(err));
    } finally {
      setCreatingEngine(false);
    }
  };

  const handlePlayEngine = async (world: EngineWorld) => {
    setLaunchBusy(world.name);
    setError(null);
    setNotice(null);
    try {
      const rd = world.renderDistance ?? engineRenderDistance;
      const be = world.backend ?? (engineBackend === 'auto' ? null : engineBackend);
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

  const handleStopEngine = async (world: string) => {
    try {
      await stopEngineGame(world);
      const s = await engineGameStatus(world);
      setRunning((prev) => ({ ...prev, [world]: s }));
    } catch (err) {
      setError(String(err));
    }
  };

  const handleOpenEngineLog = async (world: string) => {
    try {
      await openEngineLog(world);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleDeleteEngine = async () => {
    if (modal?.kind !== 'delete_engine') return;
    setBusy(true);
    setError(null);
    try {
      await deleteEngineWorld(modal.world.name, modalName);
      setModal(null);
      setModalName('');
      refresh();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const openDeleteEngineModal = (world: EngineWorld) => {
    setModal({ kind: 'delete_engine', world });
    setModalName('');
    setActionError(null);
  };

  const exeMissing = engineStatusInfo !== null && !engineStatusInfo.exeFound;

  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>Игры</h1>
          <p className="muted">Конфигурации Minecraft Original и миры NextCraft Engine.</p>
        </div>
        <div className="page-header__actions">
          <button type="button" className="button button--primary" onClick={() => onNavigate('new')}>
            Новая конфигурация
          </button>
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

      {tab !== 'engine' && (
        <div className="toolbar">
          <input
            className="input toolbar__search"
            placeholder="Поиск по имени, версии или загрузчику…"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <select
            className="select"
            value={loaderFilter}
            onChange={(e) => setLoaderFilter(e.target.value)}
          >
            <option value="all">Все типы</option>
            <option value="vanilla">Vanilla</option>
            <option value="fabric">Fabric</option>
            <option value="neoforge">NeoForge</option>
          </select>
          <select className="select" value={sort} onChange={(e) => setSort(e.target.value as SortId)}>
            {SORTS.map((s) => (
              <option key={s.id} value={s.id}>
                {s.label}
              </option>
            ))}
          </select>
          <span className="muted toolbar__count">
            {filteredInstances.length} из {instances.length}
          </span>
        </div>
      )}

      {tab === 'engine' && (
        <>
          <div className="toolbar">
            <input
              className="input toolbar__search"
              placeholder="Поиск мира…"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            <button
              type="button"
              className="button button--primary"
              onClick={() => setShowCreateEngine((v) => !v)}
            >
              {showCreateEngine ? 'Скрыть форму' : 'Новый мир'}
            </button>
            <span className="muted toolbar__count">
              {filteredEngineWorlds.length} миров
            </span>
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
            </div>
          )}

          {showCreateEngine && (
            <div className="panel form" style={{ marginBottom: '1rem' }}>
              <div className="field">
                <label htmlFor="engine-world-name">Название мира</label>
                <input
                  id="engine-world-name"
                  className="input"
                  value={engineName}
                  onChange={(e) => setEngineName(e.target.value)}
                  placeholder="Например, Survival"
                  autoFocus
                />
              </div>
              <div className="field">
                <label htmlFor="engine-world-seed">Seed (необязательно)</label>
                <input
                  id="engine-world-seed"
                  className="input mono"
                  value={engineSeed}
                  onChange={(e) => setEngineSeed(e.target.value)}
                  placeholder="Пусто — случайный"
                />
              </div>
              <div className="field">
                <label htmlFor="engine-world-rd">Дальность прорисовки</label>
                <select
                  id="engine-world-rd"
                  className="select"
                  value={engineRenderDistance}
                  onChange={(e) => setEngineRenderDistance(Number(e.target.value))}
                >
                  {RENDER_DISTANCES.map((n) => (
                    <option key={n} value={n}>
                      {n} чанков
                    </option>
                  ))}
                </select>
              </div>
              <div className="field">
                <label htmlFor="engine-world-backend">Графический backend</label>
                <select
                  id="engine-world-backend"
                  className="select"
                  value={engineBackend}
                  onChange={(e) => setEngineBackend(e.target.value)}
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
                  onClick={handleCreateEngine}
                  disabled={creatingEngine || engineName.trim().length === 0}
                >
                  {creatingEngine ? 'Создание…' : 'Создать мир'}
                </button>
              </div>
            </div>
          )}
        </>
      )}

      {error && <div className="notice notice--error">{error}</div>}
      {notice && <div className="notice notice--ok">{notice}</div>}

      {loading ? (
        <div className="card-grid">
          {[0, 1, 2].map((i) => (
            <div key={i} className="instance-card skeleton" style={{ height: 190 }} />
          ))}
        </div>
      ) : tab === 'engine' ? (
        filteredEngineWorlds.length === 0 ? (
          <EmptyState
            title="Миров Engine пока нет"
            description="Создайте первый мир NextCraft Engine."
            actionLabel="Новый мир"
            onAction={() => setShowCreateEngine(true)}
          />
        ) : (
          <div className="card-grid">
            {filteredEngineWorlds.map((world) => {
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
                    {world.sizeBytes ? `${(world.sizeBytes / 1024 / 1024).toFixed(1)} MB` : '—'} · {world.savedChunks} чанков
                  </div>
                  <div className="instance-card__actions">
                    {isRunning ? (
                      <>
                        <span className="badge badge--ok">Игра запущена</span>
                        <span className="mono muted">PID {st?.pid}</span>
                        <button
                          type="button"
                          className="button button--ghost"
                          onClick={() => handleStopEngine(world.name)}
                        >
                          Остановить
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        className="button button--primary"
                        onClick={() => handlePlayEngine(world)}
                        disabled={exeMissing || launchBusy === world.name}
                      >
                        {launchBusy === world.name ? 'Запуск…' : 'Играть'}
                      </button>
                    )}
                    <button
                      type="button"
                      className="button button--ghost"
                      onClick={() => handleOpenEngineLog(world.name)}
                    >
                      Лог
                    </button>
                  </div>
                  <div className="instance-card__actions instance-card__actions--secondary">
                    <button
                      type="button"
                      className="button button--danger button--sm"
                      onClick={() => openDeleteEngineModal(world)}
                    >
                      Удалить
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        )
      ) : filteredInstances.length === 0 ? (
        <EmptyState
          title={tab === 'all' ? 'Пока нет ни одной конфигурации' : 'Конфигураций этого типа нет'}
          description="Создайте конфигурацию Minecraft Original или откройте NextCraft Engine."
          actionLabel="Новая конфигурация"
          onAction={() => onNavigate('new')}
          secondaryLabel="Engine"
          onSecondary={() => setTab('engine')}
        />
      ) : (
        <div className="card-grid">
          {filteredInstances.map((instance) => (
            <InstanceCard
              key={instance.id}
              instance={instance}
              onManage={(item) => onNavigate('manage', item)}
              onPlay={(item) => handlePlay(item)}
              onRename={(item) => openModal('rename', item)}
              onDuplicate={(item) => handleDuplicate(item)}
              onDelete={(item) => openModal('delete', item)}
            />
          ))}
        </div>
      )}

      {modal && (
        <Modal
          title={
            modal.kind === 'rename'
              ? 'Переименовать конфигурацию'
              : modal.kind === 'delete_engine'
                ? 'Удалить мир Engine'
                : 'Удалить конфигурацию'
          }
          onClose={closeModal}
        >
          {modal.kind === 'rename' ? (
            <>
              <p className="muted">UUID конфигурации не изменится: {modal.instance.id}</p>
              <div className="field">
                <label htmlFor="rename-input">Новое название</label>
                <input
                  id="rename-input"
                  className="input"
                  value={modalName}
                  onChange={(event) => setModalName(event.target.value)}
                  autoFocus
                />
              </div>
            </>
          ) : modal.kind === 'delete_engine' ? (
            <>
              <p>
                Мир и все его сохранения будут удалены безвозвратно:{' '}
                <span className="mono">{modal.world.name}</span>
              </p>
              <div className="field">
                <label htmlFor="engine-delete-confirm">Введите название для подтверждения</label>
                <input
                  id="engine-delete-confirm"
                  className="input"
                  value={modalName}
                  onChange={(event) => setModalName(event.target.value)}
                  placeholder={modal.world.name}
                  autoFocus
                />
              </div>
            </>
          ) : (
            <>
              <p>
                Будет удалён только каталог этой конфигурации. Введите точное название для подтверждения:
              </p>
              <p className="mono">{modal.instance.name}</p>
              <div className="field">
                <label htmlFor="delete-confirm">Подтверждение</label>
                <input
                  id="delete-confirm"
                  className="input"
                  value={modalName}
                  onChange={(event) => setModalName(event.target.value)}
                  placeholder={modal.instance.name}
                  autoFocus
                />
              </div>
            </>
          )}
          {actionError && <p className="notice notice--error">{actionError}</p>}
          <div className="modal__footer">
            <button type="button" className="button button--ghost" onClick={closeModal} disabled={busy}>
              Отмена
            </button>
            <button
              type="button"
              className={`button ${modal.kind === 'delete' || modal.kind === 'delete_engine' ? 'button--danger' : 'button--primary'}`}
              onClick={modal.kind === 'delete_engine' ? handleDeleteEngine : handleConfirm}
              disabled={busy || !canConfirm}
            >
              {busy ? 'Выполняется…' : modal.kind === 'rename' ? 'Сохранить' : 'Удалить'}
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}
