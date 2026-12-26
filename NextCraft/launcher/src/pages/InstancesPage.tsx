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
    title: 'Профили',
    desc: 'Игровые профили Minecraft Original и NextCraft Engine с изолированными данными.',
  },
  vanilla: {
    title: 'Vanilla',
    desc: 'Чистый Minecraft Java Edition без модов и загрузчиков.',
  },
  modded: {
    title: 'Modded',
    desc: 'Профили с Fabric и NeoForge — моды и сборки.',
  },
  engine: {
    title: 'NextCraft Engine',
    desc: 'Профили собственного движка NextCraft.',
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

export default function InstancesPage({ onNavigate, preset = 'all', bare = false }: Props) {
  const [instances, setInstances] = useState<Instance[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [modal, setModal] = useState<ModalState>(null);
  const [modalName, setModalName] = useState('');
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const filtered = useMemo(
    () => instances.filter((i) => matchesPreset(i, preset)),
    [instances, preset],
  );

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
      onNavigate('engine');
      return;
    }
    setError(null);
    setNotice(null);
    try {
      const info = await launchGame(instance.id);
      setNotice(`Игра запущена: ${instance.name} (PID ${info.pid}). Управление — в карточке профиля.`);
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
              Новый профиль
            </button>
          </div>
        )}
      </header>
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
              ? 'Пока нет ни одного профиля'
              : preset === 'vanilla'
                ? 'Vanilla-профилей нет'
                : preset === 'modded'
                  ? 'Modded-профилей нет'
                  : 'Профилей движка нет'
          }
          description={
            preset === 'engine'
              ? 'Миры NextCraft Engine управляются в разделе «NextCraft Engine».'
              : 'Создайте профиль Minecraft Original или откройте раздел NextCraft Engine.'
          }
          actionLabel={preset === 'engine' ? 'Открыть Engine' : 'Новый профиль'}
          onAction={() => (preset === 'engine' ? onNavigate('engine') : onNavigate('new'))}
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
          title={modal.kind === 'rename' ? 'Переименовать профиль' : 'Удалить профиль'}
          onClose={closeModal}
        >
          {modal.kind === 'rename' ? (
            <>
              <p className="muted">UUID профиля не изменится: {modal.instance.id}</p>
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
                Будет удалён только каталог этого профиля. Введите точное название для подтверждения:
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
