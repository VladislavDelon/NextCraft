import { useEffect, useState } from 'react';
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
}

type ModalState = { kind: 'rename' | 'delete'; instance: Instance } | null;
type ModeFilter = 'all' | Instance['game_type'];

const MODES: {
  id: Exclude<ModeFilter, 'all'>;
  title: string;
  desc: string;
  tag: string;
}[] = [
  {
    id: 'minecraft_original',
    title: 'Minecraft Original',
    desc: 'Классический Minecraft Java Edition: Vanilla, NeoForge, Fabric, моды и сборки.',
    tag: 'MINECRAFT ORIGINAL',
  },
  {
    id: 'nextcraft_engine',
    title: 'NextCraft Engine',
    desc: 'Самостоятельная игра на собственном движке NextCraft — без Java и авторизации.',
    tag: 'NEXTCRAFT ENGINE',
  },
];

export default function InstancesPage({ onNavigate }: Props) {
  const [instances, setInstances] = useState<Instance[]>([]);
  const [mode, setMode] = useState<ModeFilter>('all');
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [modal, setModal] = useState<ModalState>(null);
  const [modalName, setModalName] = useState('');
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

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
      setNotice(`Игра запущена: ${instance.name} (PID ${info.pid}). Управление — в карточке сборки.`);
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

  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>Мои сборки</h1>
          <p className="muted">Игровые профили Minecraft Original и NextCraft Engine с изолированными данными.</p>
        </div>
        <div className="page-header__actions">
          <button type="button" className="button button--ghost" disabled title="Импорт сборок — следующий этап">
            Импорт сборки
          </button>
          <button type="button" className="button button--ghost" onClick={() => onNavigate('settings')}>
            Настройки
          </button>
          <button type="button" className="button button--primary" onClick={() => onNavigate('new')}>
            Новая сборка
          </button>
        </div>
      </header>

      {error && <div className="notice notice--error">{error}</div>}
      {notice && <div className="notice notice--ok">{notice}</div>}

      <div className="mode-cards">
        {MODES.map((m) => (
          <button
            key={m.id}
            type="button"
            className={`mode-card ${mode === m.id ? 'mode-card--active' : ''}`}
            onClick={() => {
              setMode(mode === m.id ? 'all' : m.id);
              if (m.id === 'nextcraft_engine') onNavigate('engine');
            }}
          >
            <span className="mode-card__tag">{m.tag}</span>
            <span className="mode-card__title">{m.title}</span>
            <span className="mode-card__desc muted">{m.desc}</span>
          </button>
        ))}
      </div>

      {loading ? (
        <EmptyState title="Загрузка сборок…" description="Читаем instance.json из runtime data directory." />
      ) : instances.filter((i) => mode === 'all' || i.game_type === mode).length === 0 ? (
        <EmptyState
          title={mode === 'all' ? 'Пока нет ни одной сборки' : 'В этом режиме сборок нет'}
          description="Создайте профиль Minecraft Original или откройте раздел NextCraft Engine."
          actionLabel="Создать сборку"
          onAction={() => onNavigate('new')}
          secondaryLabel="Настройки"
          onSecondary={() => onNavigate('settings')}
        />
      ) : (
        <div className="card-grid">
          {instances
            .filter((i) => mode === 'all' || i.game_type === mode)
            .map((instance) => (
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
          title={modal.kind === 'rename' ? 'Переименовать сборку' : 'Удалить сборку'}
          onClose={closeModal}
        >
          {modal.kind === 'rename' ? (
            <>
              <p className="muted">UUID сборки не изменится: {modal.instance.id}</p>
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
                Будет удалён только каталог этой сборки. Введите точное название для подтверждения:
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
