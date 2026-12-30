import { useEffect, useState } from 'react';
import EmptyState from '../components/EmptyState';
import InstallPanel from '../components/InstallPanel';
import LaunchPanel from '../components/LaunchPanel';
import ModsPanel from '../components/ModsPanel';
import { engineStatus, listEngineWorlds, updateInstanceSettings } from '../api';
import DeleteInstanceModal from '../components/DeleteInstanceModal';
import type { EngineStatus, EngineWorld, GameType, Instance, InstanceStatus, LoaderType, UpdateSettingsPatch } from '../types';

interface Props {
  instance: Instance | null;
  onBack: () => void;
  onOpenCatalog?: () => void;
  onOpenEngine?: () => void;
}

const BASE_TABS = ['Моды', 'Конфиги', 'Миры', 'Логи', 'Настройки'] as const;

const GAME_LABELS: Record<GameType, string> = {
  minecraft_original: 'Minecraft Original',
  nextcraft_engine: 'NextCraft Engine',
};

const STATUS_LABELS: Record<InstanceStatus, string> = {
  not_installed: 'Не установлена',
  in_development: 'В разработке',
  installed: 'Установлена',
};

const LOADER_LABELS: Record<LoaderType, string> = {
  vanilla: 'Vanilla',
  neoforge: 'NeoForge',
  fabric: 'Fabric',
};

function subtitle(instance: Instance): string {
  if (instance.game_type === 'nextcraft_engine') {
    return 'NextCraft Engine · в разработке';
  }
  const loader = instance.loader_type ? LOADER_LABELS[instance.loader_type] : '—';
  const loaderVersion = instance.loader_version ? ` ${instance.loader_version}` : '';
  return `Minecraft ${instance.minecraft_version ?? '—'} · ${loader}${loaderVersion}`;
}

export default function ManageInstancePage({ instance, onBack, onOpenCatalog, onOpenEngine }: Props) {
  const [deleting, setDeleting] = useState(false);
  const [tab, setTab] = useState<string>('Моды');
  const [current, setCurrent] = useState<Instance | null>(instance);
  const [javaPath, setJavaPath] = useState('');
  const [memoryMb, setMemoryMb] = useState('4096');
  const [memoryMode, setMemoryMode] = useState<'auto' | 'manual'>('manual');
  const [saving, setSaving] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [engineInfo, setEngineInfo] = useState<EngineStatus | null>(null);
  const [engineWorlds, setEngineWorlds] = useState<EngineWorld[]>([]);

  useEffect(() => {
    setCurrent(instance);
    setJavaPath(instance?.java_settings?.path ?? '');
    setMemoryMb(String(instance?.memory_settings.memory_mb ?? 4096));
    setMemoryMode(instance?.memory_settings.mode === 'auto' ? 'auto' : 'manual');
    setMessage(null);
    setError(null);
    if (instance?.game_type === 'nextcraft_engine') {
      engineStatus().then(setEngineInfo).catch(() => setEngineInfo(null));
      listEngineWorlds().then(setEngineWorlds).catch(() => setEngineWorlds([]));
    } else {
      setEngineInfo(null);
      setEngineWorlds([]);
    }
  }, [instance]);

  if (!current) {
    return (
      <div className="page">
        <EmptyState
          title="Сборка не выбрана"
          description="Откройте карточку конфигурации на экране «Игровые конфигурации», чтобы управлять её данными."
          actionLabel="К конфигурациям"
          onAction={onBack}
        />
      </div>
    );
  }

  const isOriginal = current.game_type === 'minecraft_original';
  const tabs = isOriginal
    ? [...BASE_TABS.slice(0, 4), 'Установка', ...BASE_TABS.slice(4)]
    : [...BASE_TABS];
  const memoryValue = Number(memoryMb);
  const memoryValid =
    memoryMode === 'auto' ||
    (Number.isInteger(memoryValue) && memoryValue >= 512 && memoryValue <= 65536);

  const handleSave = async () => {
    if (!memoryValid) {
      setError('memory_mb должен быть целым числом от 512 до 65536');
      return;
    }
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      const patch: UpdateSettingsPatch = {
        memory_settings: {
          memory_mb: memoryMode === 'manual' ? memoryValue : (instance?.memory_settings.memory_mb ?? 4096),
          mode: memoryMode,
        },
      };
      if (isOriginal) {
        patch.java_settings = { path: javaPath.trim() || null };
      }
      const updated = await updateInstanceSettings({ id: current.id, patch });
      setCurrent(updated);
      setMessage('Настройки сохранены.');
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="page">
      <header className="page-header page-header--sticky">
        <div>
          <h1>{current.name}</h1>
          <p className="muted">{subtitle(current)}</p>
        </div>
        <div className="page-header__actions">
          <span className={`badge ${isOriginal ? 'badge--original' : 'badge--engine'}`}>
            {GAME_LABELS[current.game_type]}
          </span>
          <span className="badge badge--status">{STATUS_LABELS[current.status]}</span>
          <button type="button" className="button button--danger" onClick={() => setDeleting(true)}>
            Удалить конфигурацию
          </button>
          <button type="button" className="button button--ghost" onClick={onBack}>
            ← К конфигурациям
          </button>
        </div>
      </header>
      {deleting && <DeleteInstanceModal instance={current} onClose={() => setDeleting(false)} onDeleted={onBack} />}

      <div className="tabs" role="tablist">
        {tabs.map((item) => (
          <button
            key={item}
            type="button"
            role="tab"
            aria-selected={tab === item}
            className={`tab ${tab === item ? 'tab--active' : ''}`}
            onClick={() => setTab(item)}
          >
            {item}
          </button>
        ))}
      </div>

      <div className="panel tab-panel">
        {tab === 'Моды' && isOriginal && (
          <ModsPanel instance={current} onOpenCatalog={onOpenCatalog} />
        )}
        {tab === 'Моды' && !isOriginal && (
          <EmptyState
            title="Модов пока нет"
            description="Управление модами движка появится вместе с реализацией NextCraft Engine."
          />
        )}
        {tab === 'Конфиги' && (
          <EmptyState title="Конфиги" description={`Файлы конфигурации сборки: ${current.game_directory}/config.`} />
        )}
        {tab === 'Миры' && isOriginal && (
          <EmptyState title="Миры" description={`Сохранения сборки: ${current.game_directory}/saves.`} />
        )}
        {tab === 'Миры' && !isOriginal && (
          <div className="settings-list">
            <p className="muted">
              Миры NextCraft Engine хранятся в <span className="mono">data/engine/worlds/</span> и
              управляются в разделе «NextCraft Engine» — там создаются новые миры, выбирается seed
              и запускается игра.
            </p>
            {engineWorlds.length > 0 && (
              <div className="settings-list">
                {engineWorlds.map((world) => (
                  <div className="settings-row" key={world.name}>
                    <span>{world.name}</span>
                    <span className="mono muted">
                      seed {world.seed} · {world.savedChunks} чанков
                    </span>
                  </div>
                ))}
              </div>
            )}
            {onOpenEngine && (
              <div className="form__footer">
                <button type="button" className="button button--primary" onClick={onOpenEngine}>
                  Открыть NextCraft Engine
                </button>
              </div>
            )}
          </div>
        )}
        {tab === 'Логи' && (
          <EmptyState title="Логи" description={`Логи сборки: ${current.game_directory}/logs.`} />
        )}
        {tab === 'Установка' && isOriginal && (
          <>
            <InstallPanel instance={current} onInstanceUpdated={setCurrent} />
            <LaunchPanel instance={current} />
          </>
        )}
        {tab === 'Настройки' && (
          <div className="settings-list">
            <div className="settings-row">
              <span>ID (UUID)</span>
              <span className="mono">{current.id}</span>
            </div>
            <div className="settings-row">
              <span>Создана</span>
              <span className="mono">{current.created_at}</span>
            </div>
            <div className="settings-row">
              <span>Обновлена</span>
              <span className="mono">{current.updated_at}</span>
            </div>

            {isOriginal ? (
              <>
                <div className="field">
                  <label htmlFor="mc-version">Версия Minecraft</label>
                  <input id="mc-version" className="input" value={current.minecraft_version ?? ''} disabled />
                </div>
                <div className="field">
                  <label htmlFor="loader-info">Загрузчик</label>
                  <input
                    id="loader-info"
                    className="input"
                    value={
                      current.loader_type
                        ? `${LOADER_LABELS[current.loader_type]}${current.loader_version ? ` ${current.loader_version}` : ''}`
                        : ''
                    }
                    disabled
                  />
                </div>
                <div className="field">
                  <label htmlFor="java-path">Путь к Java</label>
                  <input
                    id="java-path"
                    className="input mono"
                    value={javaPath}
                    onChange={(event) => setJavaPath(event.target.value)}
                    placeholder="Авто (Java 21 для Minecraft 1.21.1)"
                  />
                </div>
              </>
            ) : (
              <>
                <div className="field">
                  <label htmlFor="engine-version">Версия движка</label>
                  <input
                    id="engine-version"
                    className="input"
                    value={current.engine_settings?.runtime_version ?? '0.1.0 (prototype)'}
                    disabled
                  />
                </div>
                <div className="field">
                  <label htmlFor="runtime-path">Runtime path</label>
                  <input
                    id="runtime-path"
                    className="input mono"
                    value={engineInfo?.exePath ?? current.engine_settings?.runtime_path ?? ''}
                    placeholder={engineInfo ? '' : 'nextcraft-engine.exe не найден'}
                    disabled
                  />
                </div>
                {!engineInfo?.exeFound && (
                  <p className="notice notice--error">
                    Движок не найден. Соберите его в NextCraft/engine или положите exe в
                    data/engine/bin/.
                  </p>
                )}
                <div className="field">
                  <label htmlFor="user-data">Пользовательские данные</label>
                  <input
                    id="user-data"
                    className="input mono"
                    value={current.engine_settings?.user_data_dir ?? 'nextcraft'}
                    disabled
                  />
                </div>
              </>
            )}

            <div className="field">
              <label htmlFor="memory-mode">Режим памяти</label>
              <select
                id="memory-mode"
                className="select"
                value={memoryMode}
                onChange={(event) => setMemoryMode(event.target.value as 'auto' | 'manual')}
              >
                <option value="auto">AUTO — лаунчер подберёт безопасное значение</option>
                <option value="manual">MANUAL — ручное значение</option>
              </select>
            </div>
            {memoryMode === 'manual' && (
              <div className="field">
                <label htmlFor="memory-mb">Оперативная память, MB</label>
                <input
                  id="memory-mb"
                  className="input"
                  type="number"
                  min={512}
                  max={65536}
                  step={512}
                  value={memoryMb}
                  onChange={(event) => setMemoryMb(event.target.value)}
                />
              </div>
            )}

            {message && <p className="notice notice--ok">{message}</p>}
            {error && <p className="notice notice--error">{error}</p>}

            <div className="form__footer">
              <button type="button" className="button button--primary" onClick={handleSave} disabled={saving || !memoryValid}>
                {saving ? 'Сохранение…' : 'Сохранить настройки'}
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
