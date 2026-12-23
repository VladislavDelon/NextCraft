import { useState } from 'react';
import SectionCard from '../components/SectionCard';
import { ensureDataDir } from '../api';
import type { DataDirInfo } from '../types';

interface Props {
  dataDir: DataDirInfo | null;
  onDataDirChanged: () => void;
}

export default function SettingsPage({ dataDir, onDataDirChanged }: Props) {
  const [ensuring, setEnsuring] = useState(false);
  const [message, setMessage] = useState<string | undefined>();
  const [error, setError] = useState<string | undefined>();

  const handleEnsure = async () => {
    setEnsuring(true);
    setError(undefined);
    setMessage(undefined);
    try {
      const result = await ensureDataDir();
      setMessage(
        result.rootExisted
          ? `Структура уже существовала: ${result.path}`
          : `Создано каталогов: ${result.createdDirs.length}. Путь: ${result.path}`,
      );
      onDataDirChanged();
    } catch (err) {
      setError(String(err));
    } finally {
      setEnsuring(false);
    }
  };

  return (
    <div className="page page--narrow">
      <header className="page-header">
        <div>
          <h1>Настройки</h1>
          <p className="muted">Параметры Launcher. Файловые операции выполняются только через Rust backend.</p>
        </div>
      </header>

      <SectionCard title="Общие" description="Язык и базовые параметры интерфейса.">
        <div className="settings-list">
          <label className="settings-row">
            <span>Язык</span>
            <select className="select select--sm" disabled>
              <option>Русский</option>
              <option>English</option>
            </select>
          </label>
          <label className="settings-row">
            <span>Тема</span>
            <select className="select select--sm" defaultValue="dark">
              <option value="dark">Тёмная</option>
            </select>
          </label>
        </div>
      </SectionCard>

      <SectionCard title="Внешний вид" description="Акценты и плотность интерфейса.">
        <div className="settings-list">
          <label className="settings-row">
            <span>Акцент</span>
            <select className="select select--sm" disabled>
              <option>NextCraft Blue</option>
            </select>
          </label>
          <label className="settings-row">
            <span>Анимации</span>
            <input type="checkbox" defaultChecked disabled />
          </label>
        </div>
      </SectionCard>

      <SectionCard title="Java" description="Выбор Java для сборок. Автоопределение появится на Stage L4.">
        <div className="settings-list">
          <div className="settings-row">
            <span>Режим</span>
            <span className="mono">Авто (Java 21 для Minecraft 1.21.1)</span>
          </div>
          <div className="settings-row">
            <span>Путь к Java</span>
            <span className="mono muted">Не задан</span>
          </div>
        </div>
      </SectionCard>

      <SectionCard title="Оперативная память" description="Лимит RAM для запуска игры.">
        <div className="settings-list">
          <div className="settings-row">
            <span>По умолчанию</span>
            <span className="mono">4096 MB</span>
          </div>
          <input type="range" min={2048} max={16384} step={512} defaultValue={4096} disabled />
        </div>
      </SectionCard>

      <SectionCard
        title="Папки"
        description="Runtime data directory: %APPDATA%/NextCraft. Игровые сборки здесь не создаются автоматически."
      >
        <div className="settings-list">
          <div className="settings-row">
            <span>Data dir</span>
            <span className="mono">{dataDir ? dataDir.path : 'Загрузка…'}</span>
          </div>
          <div className="settings-row">
            <span>Существует</span>
            <span className="mono">{dataDir ? (dataDir.exists ? 'да' : 'нет') : '—'}</span>
          </div>
          <div className="settings-row">
            <span />
            <button type="button" className="button button--primary" onClick={handleEnsure} disabled={ensuring}>
              {ensuring ? 'Создание…' : 'Создать структуру данных'}
            </button>
          </div>
          {message && <p className="notice notice--ok">{message}</p>}
          {error && <p className="notice notice--error">{error}</p>}
        </div>
      </SectionCard>

      <SectionCard title="Резервные копии" description="Резервные копии сборок перед опасными изменениями.">
        <div className="settings-list">
          <label className="settings-row">
            <span>Автобэкап перед удалением</span>
            <input type="checkbox" defaultChecked disabled />
          </label>
          <div className="settings-row">
            <span>Каталог</span>
            <span className="mono muted">%APPDATA%/NextCraft/backups</span>
          </div>
        </div>
      </SectionCard>
    </div>
  );
}
