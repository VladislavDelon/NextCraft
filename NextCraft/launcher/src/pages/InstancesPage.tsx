import { useEffect, useMemo, useState } from 'react';
import EmptyState from '../components/EmptyState';
import InstanceCard from '../components/InstanceCard';
import Modal from '../components/Modal';
import {
  deleteInstance,
  duplicateInstance,
  launchGame,
  listInstances,
  renameInstance,
} from '../api';
import type { Instance, View } from '../types';

interface Props {
  onNavigate: (view: View, instance?: Instance | null) => void;
  preset?: 'all' | 'vanilla' | 'modded' | 'engine';
  bare?: boolean;
}

const PRESET_META: Record<NonNullable<Props['preset']>, { title: string; desc: string }> = {
  all: {
    title: 'Игровые конфигурации',
    desc: 'Отдельные установки игры: своя версия Minecraft, загрузчик, моды, Java и память. Данные изолированы по пользователям.',
  },
  vanilla: {
    title: 'Vanilla',
    desc: 'Чистый Minecraft Java Edition без модов и загрузчиков.',
  },
  modded: {
    title: 'Modded',
    desc: 'Конфигурации с Fabric и NeoForge — моды и сборки.',
  },
  engine: {
    title: 'NextCraft Engine',
    desc: 'Конфигурации собственного движка NextCraft.',
  },
};

type ModalState = { kind: 'rename' | 'delete'; instance: Instance } | null;

function matchesPreset(instance: Instance, preset: Props['preset']): boolean {
  if (!preset || preset === 'all') return true;
  if (preset === 'engine') return instance.game_type === 'nextcraft_engine';
  if (instance.game_type !== 'minecraft_original') return false;
  if (preset === 'vanilla') return instance.loader_type === 'vanilla';
  if (preset === 'modded') {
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

export default function InstancesPage({ onNavigate, preset = 'all', bare = false }: Props) {
  const [instances, setInstances] = useState<Instance[]>([]);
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

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    let list = instances.filter((i) => matchesPreset(i, preset));
    if (loaderFilter !== 'all') {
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
  }, [instances, preset, search, loaderFilter, sort]);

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
      onNavigate('worlds');
      return;
    }
    setError(null);
    setNotice(null);
    try {
      const info = await launchGame(instance.id);
      setNotice(`Игра запущена: ${instance.name} (PID ${info.pid}). Управление — в карточке конфигурации.`);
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
      if (modal.kind === 'rename') {
        await renameInstance({ id: modal.instance.id, name: modalName });
      } else {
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

  const deleteMatches = modal?.kind === 'delete' && modalName.trim() === modal.instance.name;
  const renameValid = modal?.kind === 'rename' && modalName.trim().length > 0;
  const canConfirm = modal?.kind === 'delete' ? deleteMatches : renameValid;
  const meta = PRESET_META[preset];
  const showHeaderActions = preset === 'all' || preset === 'modded' || preset === 'vanilla';

  return (
    <div className="page">
      {!bare && (
      <header className="page-header">
        <div>
          <h1>{meta.title}</h1>
          <p className="muted">{meta.desc}</p>
        </div>
        {showHeaderActions && (
          <div className="page-header__actions">
            <button type="button" className="button button--ghost" onClick={() => onNavigate('settings')}>
              Настройки
            </button>
            <button type="button" className="button button--primary" onClick={() => onNavigate('new')}>
              Новая конфигурация
            </button>
          </div>
        )}
      </header>
      )}

      {!bare && (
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
            <option value="engine">NextCraft Engine</option>
          </select>
          <select className="select" value={sort} onChange={(e) => setSort(e.target.value as SortId)}>
            {SORTS.map((s) => (
              <option key={s.id} value={s.id}>
                {s.label}
              </option>
            ))}
          </select>
          <span className="muted toolbar__count">
            {filtered.length} из {instances.length}
          </span>
        </div>
      )}

      {error && <div className="notice notice--error">{error}</div>}
      {notice && <div className="notice notice--ok">{notice}</div>}

      {loading ? (
        <div className="card-grid">
          {[0, 1, 2].map((i) => (
            <div key={i} className="instance-card skeleton" style={{ height: 190 }} />
          ))}
        </div>
      ) : filtered.length === 0 ? (
        <EmptyState
          title={
            preset === 'all'
              ? 'Пока нет ни одной конфигурации'
              : preset === 'vanilla'
                ? 'Vanilla-конфигураций нет'
                : preset === 'modded'
                  ? 'Modded-конфигураций нет'
                  : 'Конфигураций движка нет'
          }
          description={
            preset === 'engine'
              ? 'Миры NextCraft Engine управляются в разделе «NextCraft Engine».'
              : 'Создайте конфигурацию Minecraft Original или откройте раздел NextCraft Engine.'
          }
          actionLabel={preset === 'engine' ? 'Открыть Engine' : 'Новая конфигурация'}
          onAction={() => (preset === 'engine' ? onNavigate('worlds') : onNavigate('new'))}
          secondaryLabel="Настройки"
          onSecondary={() => onNavigate('settings')}
        />
      ) : (
        <div className="card-grid">
          {filtered.map((instance) => (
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
          title={modal.kind === 'rename' ? 'Переименовать конфигурацию' : 'Удалить конфигурацию'}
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
              className={`button ${modal.kind === 'delete' ? 'button--danger' : 'button--primary'}`}
              onClick={handleConfirm}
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
