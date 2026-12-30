import { useEffect, useMemo, useState } from 'react';
import EmptyState from '../components/EmptyState';
import InstanceCard from '../components/InstanceCard';
import Modal from '../components/Modal';
import DeleteInstanceModal from '../components/DeleteInstanceModal';
import {
  duplicateInstance,
  launchGame,
  listInstances,
  renameInstance,
  getActiveInstance,
  setActiveInstance,
  clearActiveInstance,
} from '../api';
import type { Instance, View } from '../types';

interface Props {
  onNavigate: (view: View, instance?: Instance | null) => void;
}

type GamesTab = 'all' | 'minecraft' | 'modded';

const TABS: { id: GamesTab; label: string }[] = [
  { id: 'all', label: 'Все' },
  { id: 'minecraft', label: 'Minecraft' },
  { id: 'modded', label: 'Modded' },
];

type ModalState = { instance: Instance } | null;

function matchesTab(instance: Instance, tab: GamesTab): boolean {
  // NextCraft Engine lives in its own section.
  if (instance.game_type !== 'minecraft_original') return false;
  if (tab === 'all') return true;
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
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [modal, setModal] = useState<ModalState>(null);
  const [deleting, setDeleting] = useState<Instance | null>(null);
  const [modalName, setModalName] = useState('');
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const [loaderFilter, setLoaderFilter] = useState('all');
  const [sort, setSort] = useState<SortId>('updated');
  const [tab, setTab] = useState<GamesTab>('all');

  // Активный инстанс для установки модов
  const [activeInstanceId, setActiveInstanceIdState] = useState<string | null>(null);

  const filteredInstances = useMemo(() => {
    const q = search.trim().toLowerCase();
    let list = instances.filter((i) => matchesTab(i, tab));
    if (loaderFilter !== 'all') {
      list = list.filter((i) => i.loader_type === loaderFilter);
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

  const refresh = () => {
    listInstances()
      .then(setInstances)
      .catch((err) => setError(String(err)))
      .finally(() => setLoading(false));
  };

  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Загрузка активного инстанса
  useEffect(() => {
    getActiveInstance()
      .then((inst) => setActiveInstanceIdState(inst?.id ?? null))
      .catch(() => setActiveInstanceIdState(null));
  }, []);

  // Активация инстанса
  const handleActivate = async (instance: Instance) => {
    if (instance.game_type === 'nextcraft_engine') return;
    try {
      if (activeInstanceId === instance.id) {
        await clearActiveInstance();
        setActiveInstanceIdState(null);
      } else {
        await setActiveInstance(instance.id);
        setActiveInstanceIdState(instance.id);
      }
    } catch (err) {
      setActionError(String(err));
    }
  };

  const openModal = (instance: Instance) => {
    setModal({ instance });
    setModalName(instance.name);
    setActionError(null);
  };

  const closeModal = () => {
    if (busy) return;
    setModal(null);
    setActionError(null);
  };

  const handlePlay = async (instance: Instance) => {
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
      await renameInstance({ id: modal.instance.id, name: modalName });
      setModal(null);
      refresh();
    } catch (err) {
      setActionError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>Игры</h1>
          <p className="muted">Конфигурации Minecraft Original.</p>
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
            {filteredInstances.length} из {instances.filter((i) => i.game_type === 'minecraft_original').length}
          </span>
        </div>

      {error && <div className="notice notice--error">{error}</div>}
      {notice && <div className="notice notice--ok">{notice}</div>}

      {loading ? (
        <div className="card-grid">
          {[0, 1, 2].map((i) => (
            <div key={i} className="instance-card skeleton" style={{ height: 190 }} />
          ))}
        </div>
      ) : filteredInstances.length === 0 ? (
        <EmptyState
          title={tab === 'all' ? 'Пока нет ни одной конфигурации' : 'Конфигураций этого типа нет'}
          description="Создайте конфигурацию Minecraft Original."
          actionLabel="Новая конфигурация"
          onAction={() => onNavigate('new')}
        />
      ) : (
        <div className="card-grid">
          {filteredInstances.map((instance) => (
            <InstanceCard
              key={instance.id}
              instance={instance}
              onManage={(item) => onNavigate('manage', item)}
              onPlay={(item) => handlePlay(item)}
              onRename={openModal}
              onDuplicate={(item) => handleDuplicate(item)}
              onDelete={setDeleting}
              onActivate={handleActivate}
              isActive={activeInstanceId === instance.id}
            />
          ))}
        </div>
      )}

      {deleting && (
        <DeleteInstanceModal
          instance={deleting}
          onClose={() => setDeleting(null)}
          onDeleted={() => {
            setDeleting(null);
            refresh();
          }}
        />
      )}

      {modal && (
        <Modal
          title="Переименовать конфигурацию"
          onClose={closeModal}
        >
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
          {actionError && <p className="notice notice--error">{actionError}</p>}
          <div className="modal__footer">
            <button type="button" className="button button--ghost" onClick={closeModal} disabled={busy}>
              Отмена
            </button>
            <button
              type="button"
              className="button button--primary"
              onClick={handleConfirm}
              disabled={busy || !modalName.trim()}
            >
              {busy ? 'Выполняется…' : 'Сохранить'}
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}
