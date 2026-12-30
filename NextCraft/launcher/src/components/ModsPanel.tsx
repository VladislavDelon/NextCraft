import { toastOk } from './Toast';
import { useCallback, useEffect, useState } from 'react';
import * as api from '../api';
import type { Instance, InstalledMod } from '../types';

interface Props {
  instance: Instance;
  onOpenCatalog?: () => void;
}

function formatSize(bytes: number): string {
  if (bytes <= 0) return '—';
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(2)} GB`;
  return `${mb.toFixed(1)} MB`;
}

export default function ModsPanel({ instance, onOpenCatalog }: Props) {
  const [mods, setMods] = useState<InstalledMod[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const refresh = useCallback(() => {
    api
      .listInstanceMods(instance.id)
      .then(setMods)
      .catch((err) => setError(String(err)));
  }, [instance.id]);

  useEffect(refresh, [refresh]);

  const isVanilla = instance.loader_type === 'vanilla';
  const loaderLabel =
    instance.loader_type === 'fabric' ? 'Fabric' : instance.loader_type === 'neoforge' ? 'NeoForge' : 'Vanilla';

  const handleToggle = (mod: InstalledMod) => {
    setBusy(mod.fileName);
    setError(null);
    api
      .setModEnabled(instance.id, mod.fileName, !mod.enabled)
      .then(refresh)
      .catch((err) => setError(String(err)))
      .finally(() => setBusy(null));
  };

  const checkLibraries = () => {
    api
      .repairMods(instance.id)
      .then((added) => {
        toastOk(added.length ? `Установлены библиотеки: ${added.join(', ')}` : 'Все нужные библиотеки на месте');
        refresh();
      })
      .catch((err) => setError(String(err)));
  };

  const handleDelete = (mod: InstalledMod) => {
    setBusy(mod.fileName);
    setError(null);
    api
      .deleteMod(instance.id, mod.fileName, mod.fileName)
      .then(refresh)
      .catch((err) => setError(String(err)))
      .finally(() => setBusy(null));
  };

  if (isVanilla) {
    return (
      <div className="notice">
        Vanilla-конфигурация не поддерживает моды. Создайте конфигурацию с NeoForge или Fabric, чтобы управлять модами.
      </div>
    );
  }

  return (
    <div className="settings-list">
      <div className="install-actions">
        <span className="muted">
          Конфигурация: {loaderLabel} · папка {instance.game_directory}/mods
        </span>
        <button type="button" className="button button--ghost button--sm" onClick={() => api.openModsFolder(instance.id).catch((e) => setError(String(e)))}>
          Открыть папку mods
        </button>
        <button type="button" className="button button--ghost button--sm" onClick={checkLibraries}>
          Проверить библиотеки
        </button>
        {onOpenCatalog && (
          <button type="button" className="button button--primary button--sm" onClick={onOpenCatalog}>
            Каталог модов
          </button>
        )}
      </div>

      {error && <p className="notice notice--error">{error}</p>}
      {mods === null && !error && <p className="muted">Загрузка модов…</p>}
      {mods !== null && mods.length === 0 && (
        <p className="muted">Модов пока нет. Установите мод из каталога Modrinth.</p>
      )}

      {mods !== null && mods.length > 0 && (
        <div className="mod-list">
          {mods.map((mod) => (
            <div key={mod.fileName} className={`mod-row ${mod.enabled ? '' : 'mod-row--disabled'}`}>
              <div className="mod-row__main">
                <div className="mod-row__title">
                  <strong>{mod.title}</strong>
                  <span className="muted">v{mod.version}</span>
                  <span className={`badge ${mod.enabled ? 'badge--ok' : 'badge--warn'}`}>
                    {mod.enabled ? 'включён' : 'выключен'}
                  </span>
                </div>
                <div className="muted mono mod-row__file">
                  {mod.fileName} · {formatSize(mod.size)}
                  {mod.loader !== 'unknown' ? ` · ${mod.loader}` : ''}
                  {mod.source?.projectSlug ? ` · modrinth:${mod.source.projectSlug}` : ' · manual'}
                </div>
                {mod.metadataError && (
                  <div className="notice notice--error">Метаданные не прочитаны: {mod.metadataError}</div>
                )}
              </div>
              <div className="mod-row__actions">
                <button
                  type="button"
                  className="button button--ghost button--sm"
                  disabled={busy === mod.fileName}
                  onClick={() => handleToggle(mod)}
                >
                  {mod.enabled ? 'Отключить' : 'Включить'}
                </button>
                <button
                  type="button"
                  className="button button--danger button--sm"
                  disabled={busy === mod.fileName}
                  onClick={() => handleDelete(mod)}
                >
                  Удалить
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
