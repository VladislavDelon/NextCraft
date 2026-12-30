import { useState } from 'react';
import Modal from './Modal';
import { toastError, toastOk } from './Toast';

interface Props {
  title: string;
  text: string;
  onClose: () => void;
}

/** Read-only text window with a copy button (logs, crash reports). */
export default function TextViewer({ title, text, onClose }: Props) {
  const [wrap, setWrap] = useState(false);
  const copy = () =>
    navigator.clipboard
      .writeText(text)
      .then(() => toastOk('Скопировано в буфер обмена'))
      .catch(() => toastError('Не удалось скопировать'));

  return (
    <Modal title={title} onClose={onClose}>
      <div className="install-actions" style={{ marginBottom: 10 }}>
        <button type="button" className="button button--primary button--sm" onClick={copy}>
          Копировать всё
        </button>
        <button type="button" className="button button--ghost button--sm" onClick={() => setWrap((v) => !v)}>
          {wrap ? 'Без переноса строк' : 'Переносить строки'}
        </button>
        <span className="muted">{text.split('\n').length} строк</span>
      </div>
      <pre className="log-tail text-viewer" style={{ whiteSpace: wrap ? 'pre-wrap' : 'pre' }}>
        {text || 'Пусто'}
      </pre>
    </Modal>
  );
}
