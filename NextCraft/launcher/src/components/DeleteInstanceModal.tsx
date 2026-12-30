import { useState } from 'react';
import Modal from './Modal';
import { toastOk } from './Toast';
import { deleteInstance } from '../api';
import type { Instance } from '../types';

interface Props {
  instance: Instance;
  onClose: () => void;
  onDeleted: () => void;
}

export default function DeleteInstanceModal({ instance, onClose, onDeleted }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      await deleteInstance({ id: instance.id, confirm_name: instance.name });
      toastOk(`Конфигурация «${instance.name}» удалена`);
      onDeleted();
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };

  return (
    <Modal title="Удалить конфигурацию" onClose={() => !busy && onClose()}>
      <p>
        Удалить <strong>{instance.name}</strong>? Вместе с ней удалятся её моды, миры, настройки и ресурспаки. Отменить
        это нельзя.
      </p>
      {error && <p className="notice notice--error">{error}</p>}
      <div className="modal__footer">
        <button type="button" className="button button--ghost" onClick={onClose} disabled={busy}>
          Отмена
        </button>
        <button type="button" className="button button--danger" onClick={remove} disabled={busy}>
          {busy ? 'Удаление…' : 'Удалить'}
        </button>
      </div>
    </Modal>
  );
}
