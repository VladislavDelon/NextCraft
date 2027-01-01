import { useCallback, useEffect, useMemo, useState } from 'react';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import * as api from '../api';
import type {
  InstallState,
  Instance,
  Modpack,
  ModpackSummary,
  ModrinthSearchHit,
  ModrinthVersion,
} from '../types';

const LOADER_LABELS: Record<string, string> = {
  vanilla: 'Vanilla',
  neoforge: 'NeoForge',
  fabric: 'Fabric',
};

const CATALOG_VERSIONS = [
  '1.21.8', '1.21.7', '1.21.6', '1.21.5', '1.21.4', '1.21.3', '1.21.2',
  '1.21.1', '1.21', '1.20.6', '1.20.5', '1.20.4', '1.20.3', '1.20.2', '1.20.1',
];

function fmtDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

export default function ModpacksPage({
  onInstanceCreated,
  bare = false,
}: {
  onInstanceCreated?: (id: string) => void;
  bare?: boolean;
}) {
  const [packs, setPacks] = useState<ModpackSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [detail, setDetail] = useState<Modpack | null>(null);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [installInstanceId, setInstallInstanceId] = useState('');
  const [installJob, setInstallJob] = useState<InstallState | null>(null);
  const [newProfileName, setNewProfileName] = useState('');

  // Create form
  const [showCreate, setShowCreate] = useState(false);
  const [createName, setCreateName] = useState('');
  const [createDesc, setCreateDesc] = useState('');
  const [createMc, setCreateMc] = useState('1.21.1');
  const [createLoader, setCreateLoader] = useState<'neoforge' | 'fabric'>('fabric');
  const [createLoaderVersion, setCreateLoaderVersion] = useState('');

  // Add-mod picker inside detail
  const [modQuery, setModQuery] = useState('');
  const [modHits, setModHits] = useState<ModrinthSearchHit[] | null>(null);
  const [modVersions, setModVersions] = useState<{ project: ModrinthSearchHit; versions: ModrinthVersion[] } | null>(null);

  // Modrinth modpack catalog
  const [catQuery, setCatQuery] = useState('');
  const [catMc, setCatMc] = useState('1.21.1');
  const [catLoader, setCatLoader] = useState<'any' | 'neoforge' | 'fabric' | 'vanilla'>('any');
  const [catSort, setCatSort] = useState('relevance');
  const [catHits, setCatHits] = useState<ModrinthSearchHit[] | null>(null);
  const [catBusy, setCatBusy] = useState(false);
  const [catInstalling, setCatInstalling] = useState<string | null>(null);

  const refresh = useCallback(() => {
    api.listModpacks().then(setPacks).catch((err) => setError(String(err)));
    api.listInstances().then(setInstances).catch(() => {});
  }, []);

  useEffect(refresh, [refresh]);

  const compatibleInstances = useMemo(
    () =>
      instances.filter(
        (i) =>
          i.game_type === 'minecraft_original' &&
          i.loader_type === detail?.loaderType &&
          i.minecraft_version === detail?.minecraftVersion,
      ),
    [instances, detail],
  );

  const openDetail = (id: string) => {
    setDetail(null);
    setInstallJob(null);
    setModHits(null);
    setModVersions(null);
    api.getModpack(id).then(setDetail).catch((err) => setError(String(err)));
  };

  const handleCreate = async () => {
    setError(null);
    try {
      const pack = await api.createModpack({
        name: createName,
        description: createDesc,
        minecraftVersion: createMc,
        loaderType: createLoader,
        loaderVersion: createLoaderVersion.trim() || null,
      });
      setShowCreate(false);
      setCreateName('');
      setCreateDesc('');
      setCreateLoaderVersion('');
      refresh();
      openDetail(pack.id);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleImport = async () => {
    setError(null);
    setNotice(null);
    try {
      const selected = await openDialog({
        multiple: false,
        filters: [{ name: 'Modrinth Pack', extensions: ['mrpack', 'zip'] }],
      });
      if (!selected || Array.isArray(selected)) return;
      const pack = await api.importModpack(selected);
      setNotice(`Импортирована сборка «${pack.name}» (${pack.files.length} файлов).`);
      refresh();
      openDetail(pack.id);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleExport = async (id: string, name: string) => {
    setError(null);
    try {
      const dest = await saveDialog({
        defaultPath: `${name}.mrpack`,
        filters: [{ name: 'Modrinth Pack', extensions: ['mrpack'] }],
      });
      if (!dest) return;
      const path = await api.exportModpack(id, dest);
      setNotice(`Сборка экспортирована: ${path}`);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleDelete = async (pack: ModpackSummary) => {
    if (!window.confirm(`Удалить сборку «${pack.name}»? Файлы будут удалены из хранилища сборок.`)) return;
    try {
      await api.deleteModpack(pack.id);
      if (detail?.id === pack.id) setDetail(null);
      refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  const searchMods = async () => {
    if (!detail) return;
    const loader = detail.loaderType === 'fabric' ? 'fabric' : 'neoforge';
    try {
      const result = await api.modrinthSearch(modQuery.trim(), detail.minecraftVersion, loader, 'relevance', 12, 0);
      setModHits(result.hits);
    } catch (err) {
      setError(String(err));
    }
  };

  const pickVersions = async (hit: ModrinthSearchHit) => {
    if (!detail) return;
    const loader = detail.loaderType === 'fabric' ? 'fabric' : 'neoforge';
    try {
      const versions = await api.modrinthProjectVersions(hit.projectId, detail.minecraftVersion, loader);
      setModVersions({ project: hit, versions });
    } catch (err) {
      setError(String(err));
    }
  };

  const addVersion = async (version: ModrinthVersion) => {
    if (!detail) return;
    try {
      const updated = await api.addModpackMod(detail.id, version.id);
      setDetail(updated);
      setModVersions(null);
      setModHits(null);
      setModQuery('');
    } catch (err) {
      setError(String(err));
    }
  };

  const removeFile = async (path: string) => {
    if (!detail) return;
    try {
      setDetail(await api.removeModpackFile(detail.id, path));
    } catch (err) {
      setError(String(err));
    }
  };

  const searchCatalog = async () => {
    setError(null);
    setCatBusy(true);
    try {
      const res = await api.modpackCatalogSearch(catQuery.trim(), catMc || null, catLoader, catSort, 24, 0);
      setCatHits(res.hits);
    } catch (err) {
      setError(String(err));
    } finally {
      setCatBusy(false);
    }
  };

  const installCatalogPack = async (hit: ModrinthSearchHit) => {
    setError(null);
    setNotice(null);
    setCatInstalling(hit.projectId);
    try {
      const pack = await api.downloadModrinthModpack(
        hit.projectId,
        catMc || null,
        catLoader === 'any' ? null : catLoader,
      );
      setNotice(`Сборка «${pack.name}» загружена — создайте конфигурацию или установите её в существующую.`);
      refresh();
      openDetail(pack.id);
    } catch (err) {
      setError(String(err));
    } finally {
      setCatInstalling(null);
    }
  };

  const jobId = installJob?.status === 'running' ? installJob.job_id : null;
  useEffect(() => {
    if (!jobId) return;
    const timer = window.setInterval(() => {
      api
        .installStatus(jobId)
        .then((state) => state && setInstallJob(state))
        .catch(() => {});
    }, 1000);
    return () => window.clearInterval(timer);
  }, [jobId]);

  const handleInstall = async () => {
    if (!detail || !installInstanceId) return;
    setError(null);
    try {
      const id = await api.installModpack(installInstanceId, detail.id);
      const state = await api.installStatus(id);
      if (state) setInstallJob(state);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleCreateProfile = async () => {
    if (!detail || !newProfileName.trim()) return;
    setError(null);
    try {
      const instance = await api.createInstanceFromModpack(detail.id, newProfileName.trim());
      setNotice(`Конфигурация «${instance.name}» создана. Установите Minecraft и загрузчик на вкладке «Установка», затем примените сборку.`);
      setNewProfileName('');
      onInstanceCreated?.(instance.id);
      refresh();
    } catch (err) {
      setError(String(err));
    }
  };

  return (
    <div className="page">
      {!bare && (
      <header className="page-header">
        <div>
          <h1>Модпаки</h1>
          <p className="muted">Сборки модов: создание, импорт/экспорт .mrpack, установка в конфигурации</p>
        </div>
        <div className="page-header__actions">
          <button type="button" className="button button--ghost" onClick={handleImport}>
            Импорт .mrpack
          </button>
          <button type="button" className="button button--primary" onClick={() => setShowCreate((v) => !v)}>
            {showCreate ? 'Отмена' : 'Новая сборка'}
          </button>
        </div>
      </header>
      )}

      {bare && (
        <div className="install-actions" style={{ marginBottom: '14px' }}>
          <button type="button" className="button button--ghost button--sm" onClick={handleImport}>
            Импорт .mrpack
          </button>
          <button type="button" className="button button--primary button--sm" onClick={() => setShowCreate((v) => !v)}>
            {showCreate ? 'Отмена' : 'Новая сборка'}
          </button>
        </div>
      )}

      {error && <p className="notice notice--error">{error}</p>}
      {notice && <p className="notice notice--ok">{notice}</p>}

      {showCreate && (
        <div className="panel">
          <div className="settings-list">
            <div className="field">
              <label>Название</label>
              <input className="input" value={createName} onChange={(e) => setCreateName(e.target.value)} placeholder="Моя сборка" />
            </div>
            <div className="field">
              <label>Описание</label>
              <input className="input" value={createDesc} onChange={(e) => setCreateDesc(e.target.value)} />
            </div>
            <div className="field">
              <label>Minecraft</label>
              <input className="input" value={createMc} onChange={(e) => setCreateMc(e.target.value)} />
            </div>
            <div className="field">
              <label>Загрузчик</label>
              <select className="select" value={createLoader} onChange={(e) => setCreateLoader(e.target.value as 'neoforge' | 'fabric')}>
                <option value="fabric">Fabric</option>
                <option value="neoforge">NeoForge</option>
              </select>
            </div>
            <div className="field">
              <label>Версия загрузчика (необязательно)</label>
              <input className="input mono" value={createLoaderVersion} onChange={(e) => setCreateLoaderVersion(e.target.value)} placeholder="0.20.1 / 21.1.268" />
            </div>
            <div className="form__footer">
              <button type="button" className="button button--primary" onClick={handleCreate} disabled={!createName.trim()}>
                Создать
              </button>
            </div>
          </div>
        </div>
      )}

      <div className="panel">
        <h2 style={{ margin: '0 0 4px' }}>Каталог Modrinth</h2>
        <p className="muted" style={{ margin: '0 0 12px' }}>
          Готовые сборки из каталога — скачивание импортирует .mrpack, затем создайте конфигурацию из сборки.
        </p>
        <div className="install-actions" style={{ flexWrap: 'wrap' }}>
          <input
            className="input"
            style={{ minWidth: '220px', flex: '1 1 220px' }}
            placeholder="Поиск сборок…"
            value={catQuery}
            onChange={(e) => setCatQuery(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && searchCatalog()}
          />
          <select className="select" value={catMc} onChange={(e) => setCatMc(e.target.value)}>
            <option value="">Minecraft: любая</option>
            {CATALOG_VERSIONS.map((v) => (
              <option key={v} value={v}>{v}</option>
            ))}
          </select>
          <select className="select" value={catLoader} onChange={(e) => setCatLoader(e.target.value as typeof catLoader)}>
            <option value="any">Любой загрузчик</option>
            <option value="neoforge">NeoForge</option>
            <option value="fabric">Fabric</option>
            <option value="vanilla">Vanilla</option>
          </select>
          <select className="select" value={catSort} onChange={(e) => setCatSort(e.target.value)}>
            <option value="relevance">По релевантности</option>
            <option value="downloads">По загрузкам</option>
            <option value="newest">Новые</option>
            <option value="updated">Обновлённые</option>
          </select>
          <button type="button" className="button button--primary" onClick={searchCatalog} disabled={catBusy}>
            {catBusy ? 'Поиск…' : 'Найти'}
          </button>
        </div>
        {catHits !== null && catHits.length === 0 && <p className="muted">Ничего не найдено — попробуйте другую версию или загрузчик.</p>}
        {catHits !== null && catHits.length > 0 && (
          <div className="card-grid" style={{ marginTop: '12px' }}>
            {catHits.map((hit) => (
              <div key={hit.projectId} className="card instance-card">
                <div className="instance-card__top">
                  {hit.iconUrl ? (
                    <img src={hit.iconUrl} alt="" width={40} height={40} style={{ borderRadius: '8px' }} />
                  ) : (
                    <div style={{ width: 40, height: 40, borderRadius: 8, background: 'var(--bg-soft)' }} />
                  )}
                  <div>
                    <div className="instance-card__title">{hit.title}</div>
                    <div className="muted">
                      {hit.author ?? 'unknown'} · {fmtDownloads(hit.downloads)} загрузок
                    </div>
                  </div>
                </div>
                <p className="muted instance-card__desc">{hit.description ?? ''}</p>
                <div className="instance-card__actions">
                  <button
                    type="button"
                    className="button button--primary button--sm"
                    disabled={catInstalling === hit.projectId}
                    onClick={() => installCatalogPack(hit)}
                  >
                    {catInstalling === hit.projectId ? 'Скачивание…' : 'Скачать сборку'}
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      <h2>Мои сборки</h2>
      {packs === null && !error && <p className="muted">Загрузка…</p>}
      {packs !== null && packs.length === 0 && (
        <p className="muted">Сборок пока нет. Создайте новую или импортируйте .mrpack.</p>
      )}

      {packs !== null && packs.length > 0 && (
        <div className="card-grid">
          {packs.map((pack) => (
            <div key={pack.id} className="card instance-card">
              <div className="instance-card__top">
                <div>
                  <div className="instance-card__title">{pack.name}</div>
                  <div className="muted">
                    Minecraft {pack.minecraftVersion} · {LOADER_LABELS[pack.loaderType] ?? pack.loaderType}
                    {pack.loaderVersion ? ` ${pack.loaderVersion}` : ''}
                  </div>
                </div>
              </div>
              <p className="muted instance-card__desc">{pack.description || `${pack.fileCount} файлов`}</p>
              <div className="instance-card__actions">
                <button type="button" className="button button--primary button--sm" onClick={() => openDetail(pack.id)}>
                  Открыть
                </button>
                <button type="button" className="button button--ghost button--sm" onClick={() => handleExport(pack.id, pack.name)}>
                  Экспорт
                </button>
                <button type="button" className="button button--danger button--sm" onClick={() => handleDelete(pack)}>
                  Удалить
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {detail && (
        <div className="modal-backdrop" onClick={() => !installJob?.status || installJob.status !== 'running' ? setDetail(null) : undefined}>
          <div className="modal modal--wide" onClick={(e) => e.stopPropagation()}>
            <div className="modal__header">
              <h2>{detail.name}</h2>
              <button
                type="button"
                className="button button--ghost button--sm"
                onClick={() => setDetail(null)}
                disabled={installJob?.status === 'running'}
              >
                Закрыть
              </button>
            </div>
            <div className="modal__body">
              <p className="muted">
                Minecraft {detail.minecraftVersion} · {LOADER_LABELS[detail.loaderType]}
                {detail.loaderVersion ? ` ${detail.loaderVersion}` : ''} · {detail.files.length} файлов
              </p>
              {detail.description && <p>{detail.description}</p>}

              {installJob && installJob.status !== 'done' && (
                <div className="install-progress">
                  <div className="install-progress__bar">
                    <div
                      className="install-progress__fill install-progress__fill--running"
                      style={{ width: `${Math.max(0, Math.min(100, installJob.percent))}%` }}
                    />
                  </div>
                  <div className="install-progress__meta mono">
                    <span>{installJob.stage}</span>
                    <span>{installJob.current}</span>
                    <span>
                      {installJob.done}/{installJob.total}
                    </span>
                  </div>
                  {installJob.error && <p className="notice notice--error">{installJob.error}</p>}
                  {installJob.result && <p className="notice notice--ok">{installJob.result}</p>}
                  {installJob.status === 'running' && (
                    <button type="button" className="button button--ghost button--sm" onClick={() => api.cancelInstall(installJob.job_id).catch(() => {})}>
                      Отменить
                    </button>
                  )}
                </div>
              )}

              <h3>Файлы сборки</h3>
              <div className="mod-list">
                {detail.files.map((f) => (
                  <div key={f.path} className="mod-row">
                    <div className="mod-row__main">
                      <div className="mono">{f.path}</div>
                      <div className="muted">
                        {f.size ? `${(f.size / 1024 / 1024).toFixed(1)} MB` : ''}
                        {f.env ? ` · env: ${f.env}` : ''}
                        {f.requiredManual ? ' · требуется ручная загрузка' : ''}
                      </div>
                    </div>
                    <button type="button" className="button button--danger button--sm" onClick={() => removeFile(f.path)}>
                      Убрать
                    </button>
                  </div>
                ))}
                {detail.files.length === 0 && <p className="muted">Файлов пока нет — добавьте моды ниже.</p>}
              </div>

              <h3>Добавить мод из Modrinth</h3>
              <div className="install-actions">
                <input
                  className="input"
                  placeholder="Поиск мода…"
                  value={modQuery}
                  onChange={(e) => setModQuery(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && searchMods()}
                />
                <button type="button" className="button button--primary button--sm" onClick={searchMods}>
                  Найти
                </button>
              </div>
              {modHits !== null && modHits.length === 0 && <p className="muted">Ничего не найдено.</p>}
              {modHits !== null && modHits.length > 0 && (
                <div className="mod-list">
                  {modHits.map((hit) => (
                    <div key={hit.projectId} className="mod-row">
                      <div className="mod-row__main">
                        <strong>{hit.title}</strong>
                        <div className="muted">{hit.description}</div>
                      </div>
                      <button type="button" className="button button--ghost button--sm" onClick={() => pickVersions(hit)}>
                        Версии
                      </button>
                    </div>
                  ))}
                </div>
              )}
              {modVersions && (
                <div className="mod-list">
                  <p className="muted">Версии для {modVersions.project.title}:</p>
                  {modVersions.versions.slice(0, 10).map((v) => (
                    <div key={v.id} className="mod-row">
                      <div className="mod-row__main">
                        <strong>{v.name}</strong>
                        <span className="muted mono"> {v.versionNumber}</span>
                      </div>
                      <button type="button" className="button button--primary button--sm" onClick={() => addVersion(v)}>
                        Добавить
                      </button>
                    </div>
                  ))}
                </div>
              )}

              <h3>Установка в конфигурацию</h3>
              {compatibleInstances.length === 0 ? (
                <p className="muted">
                  Нет совместимых конфигураций (Minecraft {detail.minecraftVersion} + {LOADER_LABELS[detail.loaderType]}).
                </p>
              ) : (
                <div className="install-actions">
                  <select className="select" value={installInstanceId} onChange={(e) => setInstallInstanceId(e.target.value)}>
                    <option value="">Выберите конфигурацию…</option>
                    {compatibleInstances.map((i) => (
                      <option key={i.id} value={i.id}>{i.name}</option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="button button--primary"
                    disabled={!installInstanceId || installJob?.status === 'running'}
                    onClick={handleInstall}
                  >
                    {installJob?.status === 'running' ? 'Установка…' : 'Установить сборку'}
                  </button>
                </div>
              )}

              <h3>Создать конфигурацию из сборки</h3>
              <div className="install-actions">
                <input
                  className="input"
                  placeholder="Имя новой конфигурации"
                  value={newProfileName}
                  onChange={(e) => setNewProfileName(e.target.value)}
                />
                <button
                  type="button"
                  className="button button--ghost"
                  disabled={!newProfileName.trim()}
                  onClick={handleCreateProfile}
                >
                  Создать конфигурацию
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
