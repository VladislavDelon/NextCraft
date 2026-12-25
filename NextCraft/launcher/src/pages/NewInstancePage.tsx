import { useEffect, useState } from 'react';
import { createInstance, fabricLoaderVersions, neoforgeVersions } from '../api';
import type { CreateInstanceInput, GameType, LoaderType } from '../types';

interface Props {
  onBack: () => void;
}

const STEPS = ['Название', 'Тип сборки', 'Параметры', 'Подтверждение'] as const;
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

const GAME_LABELS: Record<GameType, string> = {
  minecraft_original: 'Minecraft Original',
  nextcraft_engine: 'NextCraft Engine',
};

export default function NewInstancePage({ onBack }: Props) {
  const [step, setStep] = useState(1);
  const [name, setName] = useState('');
  const [gameType, setGameType] = useState<GameType>('minecraft_original');
  const [minecraftVersion, setMinecraftVersion] = useState('1.21.1');
  const [loaderType, setLoaderType] = useState<LoaderType>('neoforge');
  const [loaderVersion, setLoaderVersion] = useState('21.1.268');
  const [loaderVersions, setLoaderVersions] = useState<string[]>([]);
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loaderVersionsSupported =
    minecraftVersion === '1.21.1' && (loaderType === 'neoforge' || loaderType === 'fabric');

  useEffect(() => {
    if (!loaderVersionsSupported) {
      setLoaderVersions([]);
      return;
    }
    let alive = true;
    const fetchVersions =
      loaderType === 'neoforge' ? neoforgeVersions : fabricLoaderVersions;
    fetchVersions()
      .then((versions) => {
        if (!alive) return;
        setLoaderVersions(versions);
        setLoaderVersion((prev) =>
          versions.includes(prev) ? prev : versions[0] ?? prev,
        );
      })
      .catch(() => {
        if (alive) setLoaderVersions([]);
      });
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loaderType, minecraftVersion]);

  const isOriginal = gameType === 'minecraft_original';
  const nameValid = name.trim().length > 0;
  const originalValid =
    minecraftVersion.trim().length > 0 &&
    (loaderType === 'vanilla' || loaderVersion.trim().length > 0);
  const canNext = step === 1 ? nameValid : step === 3 ? isOriginal ? originalValid : true : true;

  const buildInput = (): CreateInstanceInput => {
    if (isOriginal) {
      return {
        name: name.trim(),
        game_type: 'minecraft_original',
        minecraft_version: minecraftVersion,
        loader_type: loaderType,
        loader_version: loaderType === 'vanilla' ? null : loaderVersion.trim(),
      };
    }
    return {
      name: name.trim(),
      game_type: 'nextcraft_engine',
      minecraft_version: null,
      loader_type: null,
      loader_version: null,
    };
  };

  const handleCreate = async () => {
    setCreating(true);
    setError(null);
    try {
      await createInstance(buildInput());
      onBack();
    } catch (err) {
      setError(String(err));
    } finally {
      setCreating(false);
    }
  };

  return (
    <div className="page page--narrow">
      <header className="page-header">
        <div>
          <h1>Новая сборка</h1>
          <p className="muted">Создание изолированного игрового профиля. Установка файлов — на следующих этапах.</p>
        </div>
        <button type="button" className="button button--ghost" onClick={onBack}>
          ← К сборкам
        </button>
      </header>

      <div className="wizard-steps">
        {STEPS.map((label, index) => {
          const number = index + 1;
          return (
            <div key={label} className={`wizard-step ${step === number ? 'wizard-step--active' : ''} ${step > number ? 'wizard-step--done' : ''}`}>
              <span className="wizard-step__index">{number}</span>
              <span>{label}</span>
            </div>
          );
        })}
      </div>

      <div className="panel form">
        {step === 1 && (
          <div className="field">
            <label htmlFor="instance-name">Название сборки</label>
            <input
              id="instance-name"
              className="input"
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder="Например, Survival 1.21.1"
              autoFocus
            />
            <p className="field__hint">Название можно изменить позже — UUID останется постоянным.</p>
          </div>
        )}

        {step === 2 && (
          <div className="type-grid">
            <button
              type="button"
              className={`type-card ${gameType === 'minecraft_original' ? 'type-card--selected' : ''}`}
              onClick={() => setGameType('minecraft_original')}
            >
              <strong>Minecraft Original</strong>
              <span>Vanilla, NeoForge или Fabric на официальном runtime Minecraft.</span>
            </button>
            <button
              type="button"
              className={`type-card ${gameType === 'nextcraft_engine' ? 'type-card--selected' : ''}`}
              onClick={() => setGameType('nextcraft_engine')}
            >
              <strong>NextCraft Engine</strong>
              <span>Профиль собственного движка. Статус: в разработке.</span>
              <em className="badge badge--engine">В разработке</em>
            </button>
          </div>
        )}

        {step === 3 && isOriginal && (
          <>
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
              {loaderVersionsSupported && loaderVersions.length > 0 ? (
                <select
                  id="loader-version"
                  className="select"
                  value={loaderVersion}
                  onChange={(event) => setLoaderVersion(event.target.value)}
                >
                  {loaderVersions.map((version) => (
                    <option key={version} value={version}>
                      {version}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  id="loader-version"
                  className="input"
                  value={loaderVersion}
                  onChange={(event) => setLoaderVersion(event.target.value)}
                  placeholder={loaderPlaceholder(loaderType)}
                  disabled={loaderType === 'vanilla'}
                />
              )}
              {loaderVersionsSupported && loaderVersions.length === 0 && (
                <p className="field__hint">
                  Список версий {loaderType === 'neoforge' ? 'NeoForge' : 'Fabric'} недоступен — укажите версию вручную.
                </p>
              )}
            </div>
          </>
        )}

        {step === 3 && !isOriginal && (
          <div className="notice">
            <strong>NextCraft Engine — в разработке.</strong>
            <p className="muted" style={{ margin: '8px 0 0' }}>
              Будет создан только профиль с собственной структурой каталогов. Версия runtime, Java и
              параметры графики не назначаются до реализации движка.
            </p>
          </div>
        )}

        {step === 4 && (
          <div className="settings-list">
            <div className="settings-row">
              <span>Название</span>
              <span className="mono">{name.trim()}</span>
            </div>
            <div className="settings-row">
              <span>Тип</span>
              <span className="mono">{GAME_LABELS[gameType]}</span>
            </div>
            {isOriginal ? (
              <>
                <div className="settings-row">
                  <span>Minecraft</span>
                  <span className="mono">{minecraftVersion}</span>
                </div>
                <div className="settings-row">
                  <span>Загрузчик</span>
                  <span className="mono">
                    {LOADER_OPTIONS.find((option) => option.value === loaderType)?.label}
                    {loaderType !== 'vanilla' ? ` ${loaderVersion.trim()}` : ''}
                  </span>
                </div>
                <div className="settings-row">
                  <span>Каталог игры</span>
                  <span className="mono">minecraft/</span>
                </div>
              </>
            ) : (
              <>
                <div className="settings-row">
                  <span>Runtime</span>
                  <span className="mono">не назначен</span>
                </div>
                <div className="settings-row">
                  <span>Каталог данных</span>
                  <span className="mono">nextcraft/</span>
                </div>
                <div className="settings-row">
                  <span>Статус</span>
                  <span className="mono">в разработке</span>
                </div>
              </>
            )}
          </div>
        )}

        {error && <p className="notice notice--error">{error}</p>}

        <div className="form__footer">
          <button
            type="button"
            className="button button--ghost"
            onClick={() => (step === 1 ? onBack() : setStep(step - 1))}
            disabled={creating}
          >
            {step === 1 ? 'Отмена' : 'Назад'}
          </button>
          {step < 4 ? (
            <button
              type="button"
              className="button button--primary"
              onClick={() => setStep(step + 1)}
              disabled={!canNext}
            >
              Далее
            </button>
          ) : (
            <button
              type="button"
              className="button button--primary"
              onClick={handleCreate}
              disabled={creating}
            >
              {creating ? 'Создание…' : 'Создать сборку'}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
