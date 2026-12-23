import { useState } from 'react';
import type { FormEvent } from 'react';
import type { LoaderType } from '../types';

interface Props {
  onBack: () => void;
}

const MINECRAFT_VERSIONS = ['1.21.1', '1.20.1', '1.19.4'];
const LOADER_OPTIONS: { value: LoaderType; label: string }[] = [
  { value: 'vanilla', label: 'Vanilla' },
  { value: 'neoforge', label: 'NeoForge' },
  { value: 'fabric', label: 'Fabric' },
];

function loaderPlaceholder(type: LoaderType): string {
  if (type === 'neoforge') return '21.1.238';
  if (type === 'fabric') return '0.20.1';
  return '—';
}

export default function NewInstancePage({ onBack }: Props) {
  const [name, setName] = useState('');
  const [minecraftVersion, setMinecraftVersion] = useState('1.21.1');
  const [loaderType, setLoaderType] = useState<LoaderType>('neoforge');
  const [loaderVersion, setLoaderVersion] = useState('21.1.238');
  const [installDir, setInstallDir] = useState('');

  const submit = (event: FormEvent) => {
    event.preventDefault();
  };

  return (
    <div className="page page--narrow">
      <header className="page-header">
        <div>
          <h1>Новая сборка</h1>
          <p className="muted">Параметры сборки. Создание и установка файлов появятся на Stage L3.</p>
        </div>
        <button type="button" className="button button--ghost" onClick={onBack}>
          ← К сборкам
        </button>
      </header>

      <form className="panel form" onSubmit={submit}>
        <div className="field">
          <label htmlFor="instance-name">Название</label>
          <input
            id="instance-name"
            className="input"
            value={name}
            onChange={(event) => setName(event.target.value)}
            placeholder="Например, Survival 1.21.1"
          />
        </div>

        <div className="field">
          <label htmlFor="mc-version">Версия Minecraft</label>
          <select
            id="mc-version"
            className="select"
            value={minecraftVersion}
            onChange={(event) => setMinecraftVersion(event.target.value)}
          >
            {MINECRAFT_VERSIONS.map((version) => (
              <option key={version} value={version}>
                {version}
              </option>
            ))}
          </select>
        </div>

        <div className="field">
          <label htmlFor="loader-type">Загрузчик</label>
          <select
            id="loader-type"
            className="select"
            value={loaderType}
            onChange={(event) => {
              const next = event.target.value as LoaderType;
              setLoaderType(next);
              setLoaderVersion(loaderPlaceholder(next));
            }}
          >
            {LOADER_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </div>

        <div className="field">
          <label htmlFor="loader-version">Версия загрузчика</label>
          <input
            id="loader-version"
            className="input"
            value={loaderVersion}
            onChange={(event) => setLoaderVersion(event.target.value)}
            placeholder={loaderPlaceholder(loaderType)}
            disabled={loaderType === 'vanilla'}
          />
        </div>

        <div className="field">
          <label htmlFor="install-dir">Папка установки</label>
          <input
            id="install-dir"
            className="input mono"
            value={installDir}
            onChange={(event) => setInstallDir(event.target.value)}
            placeholder="%APPDATA%/NextCraft/instances/<id>/minecraft"
          />
          <p className="field__hint">По умолчанию сборка будет создана в runtime data directory.</p>
        </div>

        <div className="form__footer">
          <button type="button" className="button button--ghost" onClick={onBack}>
            Отмена
          </button>
          <button type="submit" className="button button--primary" disabled title="Создание сборок — Stage L3">
            Создать сборку
          </button>
        </div>
        <p className="muted form__note">Кнопка станет активной после реализации Instance Manager.</p>
      </form>
    </div>
  );
}
