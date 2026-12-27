import { useEffect, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import * as api from '../api';
import type { InstallState, Instance, Modpack, ModpackSummary, ModrinthProject, ModrinthSearchHit, ModrinthVersion, InstalledMod } from '../types';

type ModsTab = 'catalog' | 'installed' | 'packs';

const TABS: { id: ModsTab; label: string }[] = [
  { id: 'catalog', label: 'Каталог' },
  { id: 'installed', label: 'Установленные' },
  { id: 'packs', label: 'Сборки' },
];

export default function ModsPage() {
  const [tab, setTab] = useState<ModsTab>('catalog');
  const [instances, setInstances] = useState<Instance[]>([]);

  // Catalog state
  const [query, setQuery] = useState('');
  const [mcFilter, setMcFilter] = useState('');
  const [loaderFilter, setLoaderFilter] = useState('');
  const [hits, setHits] = useState<ModrinthSearchHit[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [detail, setDetail] = useState<{ hit: ModrinthSearchHit; project: ModrinthProject | null } | null>(null);
  const [versions, setVersions] = useState<ModrinthVersion[] | null>(null);
  const [installJob, setInstallJob] = useState<InstallState | null>(null);
  const [installVersion, setInstallVersion] = useState<ModrinthVersion | null>(null);
  const [installInstanceId, setInstallInstanceId] = useState('');

  // Installed state
  const [selectedInstanceId, setSelectedInstanceId] = useState('');
  const [installedMods, setInstalledMods] = useState<InstalledMod[] | null>(null);

  // Modpacks state
  const [packs, setPacks] = useState<ModpackSummary[] | null>(null);
  const [packDetail, setPackDetail] = useState<Modpack | null>(null);
  const [packInstallInstanceId, setPackInstallInstanceId] = useState('');
  const [packInstallJob, setPackInstallJob] = useState<InstallState | null>(null);
  const [showCreatePack, setShowCreatePack] = useState(false);
  const [createPackName, setCreatePackName] = useState('');
  const [createPackDesc, setCreatePackDesc] = useState('');
  const [createPackMc, setCreatePackMc] = useState('1.21.1');
  const [createPackLoader, setCreatePackLoader] = useState<'neoforge' | 'fabric'>('fabric');

  useEffect(() => {
    api.listInstances().then(setInstances).catch(() => {});
    api.listModpacks().then(setPacks).catch(() => {});
  }, []);

  // Catalog search
  const runSearch = () => {
    setSearching(true);
    api.modCatalogSearch({
      query: query.trim(),
      minecraftVersion: mcFilter || null,
      loader: loaderFilter || null,
      sort: 'downloads',
      limit: 24,
      offset: 0,
    })
      .then((result) => {
        setHits(result.hits);
        setSearching(false);
      })
      .catch(() => {
        setHits([]);
        setSearching(false);
      });
  };

  useEffect(() => { runSearch(); }, [mcFilter, loaderFilter]);

  // Open mod detail
  const openDetail = (hit: ModrinthSearchHit) => {
    setDetail({ hit, project: null });
    setVersions(null);
    setInstallVersion(null);
    api.modrinthProject(hit.projectId).then((project) => setDetail((prev) => prev ? { ...prev, project } : prev)).catch(() => {});
    api.modrinthProjectVersionsAll(hit.projectId).then(setVersions).catch(() => {});
  };

  // Install mod
  const installMod = () => {
    if (!detail || !installVersion || !installInstanceId) return;
    api.startModInstall(installInstanceId, detail.hit.projectId, installVersion.id)
      .then((id) => api.installStatus(id))
      .then((state) => state && setInstallJob(state))
      .catch(() => {});
  };

  // Poll install job
  const jobId = installJob?.status === 'running' ? installJob.job_id : null;
  useEffect(() => {
    if (!jobId) return;
    const timer = window.setInterval(() => {
      api.installStatus(jobId).then((state) => state && setInstallJob(state)).catch(() => {});
    }, 1000);
    return () => window.clearInterval(timer);
  }, [jobId]);

  // Installed mods refresh
  const refreshInstalled = () => {
    if (!selectedInstanceId) return;
    api.listInstanceMods(selectedInstanceId).then(setInstalledMods).catch(() => setInstalledMods(null));
  };

  useEffect(() => { if (tab === 'installed') refreshInstalled(); }, [tab, selectedInstanceId]);

  // Modpacks
  const openPackDetail = (id: string) => {
    api.getModpack(id).then(setPackDetail).catch(() => {});
  };

  const createPack = () => {
    api.createModpack({
      name: createPackName,
      description: createPackDesc,
      minecraftVersion: createPackMc,
      loaderType: createPackLoader,
      loaderVersion: null,
    }).then(() => {
      setShowCreatePack(false);
      setCreatePackName('');
      setCreatePackDesc('');
      api.listModpacks().then(setPacks).catch(() => {});
    }).catch(() => {});
  };

  const importPack = () => {
    openDialog({ multiple: false, filters: [{ name: 'Modrinth Pack', extensions: ['mrpack', 'zip'] }] })
      .then((selected) => {
        if (!selected || Array.isArray(selected)) return;
        return api.importModpack(selected);
      })
      .then((pack) => {
        api.listModpacks().then(setPacks).catch(() => {});
        setPackDetail(pack ?? null);
      })
      .catch(() => {});
  };

  const installPack = () => {
    if (!packDetail || !packInstallInstanceId) return;
    api.installModpack(packInstallInstanceId, packDetail.id)
      .then((id) => api.installStatus(id))
      .then((state) => state && setPackInstallJob(state))
      .catch(() => {});
  };

  const packJobId = packInstallJob?.status === 'running' ? packInstallJob.job_id : null;
  useEffect(() => {
    if (!packJobId) return;
    const timer = window.setInterval(() => {
      api.installStatus(packJobId).then((state) => state && setPackInstallJob(state)).catch(() => {});
    }, 1000);
    return () => window.clearInterval(timer);
  }, [packJobId]);

  return (
    <div className="page page--wide">
      <header className="page-header">
        <div>
          <h1>Моды и сборки</h1>
          <p className="muted">Каталог Modrinth, установленные моды и модпаки.</p>
        </div>
      </header>

      <div className="tabs">
        {TABS.map((t) => (
          <button key={t.id} type="button" className={`tab ${tab === t.id ? 'tab--active' : ''}`} onClick={() => setTab(t.id)}>
            {t.label}
          </button>
        ))}
      </div>

      {tab === 'catalog' && (
        <>
          <div className="toolbar toolbar--wrap">
            <input className="input toolbar__search" placeholder="Поиск модов…" value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && runSearch()} />
            <select className="select" value={mcFilter} onChange={(e) => setMcFilter(e.target.value)}>
              <option value="">Все версии MC</option>
              <option value="1.21.1">1.21.1</option>
              <option value="1.20.4">1.20.4</option>
            </select>
            <select className="select" value={loaderFilter} onChange={(e) => setLoaderFilter(e.target.value)}>
              <option value="">Все загрузчики</option>
              <option value="fabric">Fabric</option>
              <option value="neoforge">NeoForge</option>
            </select>
            <button type="button" className="button button--primary" onClick={runSearch} disabled={searching}>
              {searching ? 'Поиск…' : 'Найти'}
            </button>
          </div>

          {hits && (
            <div className="card-grid">
              {hits.map((hit) => (
                <button key={hit.projectId} type="button" className="card instance-card mod-card" onClick={() => openDetail(hit)}>
                  <div className="instance-card__top">
                    {hit.iconUrl ? <img src={hit.iconUrl} alt="" className="mod-icon" loading="lazy" /> : <div className="mod-icon mod-icon--empty">?</div>}
                    <div>
                      <div className="instance-card__title">{hit.title}</div>
                      <div className="muted">{hit.author ?? 'unknown'} · {hit.downloads.toLocaleString()} загрузок</div>
                    </div>
                  </div>
                  <p className="muted instance-card__desc">{hit.description}</p>
                </button>
              ))}
            </div>
          )}

          {detail && (
            <div className="modal-backdrop" onClick={() => !installJob?.status || installJob.status !== 'running' ? setDetail(null) : undefined}>
              <div className="modal modal--wide" onClick={(e) => e.stopPropagation()}>
                <div className="modal__header">
                  <h2>{detail.project?.title ?? detail.hit.title}</h2>
                  <button type="button" className="button button--ghost button--sm" onClick={() => setDetail(null)} disabled={installJob?.status === 'running'}>Закрыть</button>
                </div>
                <div className="modal__body">
                  {detail.project?.description && <p>{detail.project.description}</p>}
                  <div className="mod-meta">
                    <a className="badge badge--loader" href={`https://modrinth.com/mod/${detail.project?.slug ?? detail.hit.slug}`} target="_blank" rel="noreferrer">Modrinth ↗</a>
                  </div>

                  {installJob && installJob.status !== 'done' && (
                    <div className="install-progress">
                      <div className="install-progress__bar">
                        <div className="install-progress__fill install-progress__fill--running" style={{ width: `${Math.max(0, Math.min(100, installJob.percent))}%` }} />
                      </div>
                      <div className="install-progress__meta mono">
                        <span>{installJob.stage}</span>
                        <span>{installJob.done}/{installJob.total} · {Math.round(installJob.percent)}%</span>
                      </div>
                    </div>
                  )}

                  {!installJob?.status && (
                    <div className="mod-install">
                      <h3>Установить мод</h3>
                      {versions && versions.length > 0 && (
                        <>
                          <div className="mod-versions">
                            {versions.slice(0, 8).map((v) => (
                              <div key={v.id} className={`mod-version-row ${installVersion?.id === v.id ? 'mod-version-row--active' : ''}`}>
                                <div>
                                  <strong>{v.name}</strong>
                                  <span className="muted mono"> {v.versionNumber}</span>
                                  <div className="muted">{v.loaders.join(', ')} · MC {v.gameVersions.slice(-2).join(', ')}</div>
                                </div>
                                <button type="button" className="button button--primary button--sm" onClick={() => setInstallVersion(v)}>Выбрать</button>
                              </div>
                            ))}
                          </div>
                          {installVersion && (
                            <>
                              <div className="field">
                                <label>Конфигурация</label>
                                <select className="select" value={installInstanceId} onChange={(e) => setInstallInstanceId(e.target.value)}>
                                  <option value="">Выберите конфигурацию…</option>
                                  {instances.filter((i) => i.game_type === 'minecraft_original' && (i.loader_type === 'fabric' || i.loader_type === 'neoforge')).map((i) => (
                                    <option key={i.id} value={i.id}>{i.name}</option>
                                  ))}
                                </select>
                              </div>
                              <button type="button" className="button button--primary" disabled={!installInstanceId || installJob?.status === 'running'} onClick={installMod}>
                                {installJob?.status === 'running' ? 'Установка…' : 'Установить'}
                              </button>
                            </>
                          )}
                        </>
                      )}
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}
        </>
      )}

      {tab === 'installed' && (
        <>
          <div className="toolbar">
            <select className="select" value={selectedInstanceId} onChange={(e) => setSelectedInstanceId(e.target.value)}>
              <option value="">Выберите конфигурацию…</option>
              {instances.filter((i) => i.game_type === 'minecraft_original' && (i.loader_type === 'fabric' || i.loader_type === 'neoforge')).map((i) => (
                <option key={i.id} value={i.id}>{i.name}</option>
              ))}
            </select>
          </div>
          {selectedInstanceId && installedMods ? (
            <div className="card-grid">
              {installedMods.map((mod) => (
                <article key={mod.fileName} className="instance-card">
                  <div className="instance-card__top">
                    <div>
                      <h3>{mod.title || mod.fileName}</h3>
                      <p className="muted mono">{mod.fileName}</p>
                    </div>
                    <div className="instance-card__badges">
                      <span className={`badge ${mod.enabled ? 'badge--ok' : 'badge--warn'}`}>{mod.enabled ? 'Включён' : 'Отключён'}</span>
                    </div>
                  </div>
                  <div className="instance-card__actions">
                    <button type="button" className="button button--ghost button--sm" disabled>Отключить/Включить</button>
                  </div>
                </article>
              ))}
            </div>
          ) : (
            <p className="muted">Выберите конфигурацию для просмотра установленных модов.</p>
          )}
        </>
      )}

      {tab === 'packs' && (
        <>
          <div className="page-header__actions" style={{ marginBottom: 16 }}>
            <button type="button" className="button button--ghost" onClick={importPack}>Импорт .mrpack</button>
            <button type="button" className="button button--primary" onClick={() => setShowCreatePack((v) => !v)}>{showCreatePack ? 'Отмена' : 'Новая сборка'}</button>
          </div>

          {showCreatePack && (
            <div className="panel" style={{ marginBottom: 16 }}>
              <div className="settings-list">
                <div className="field"><label>Название</label><input className="input" value={createPackName} onChange={(e) => setCreatePackName(e.target.value)} /></div>
                <div className="field"><label>Описание</label><input className="input" value={createPackDesc} onChange={(e) => setCreatePackDesc(e.target.value)} /></div>
                <div className="field"><label>Minecraft</label><input className="input" value={createPackMc} onChange={(e) => setCreatePackMc(e.target.value)} /></div>
                <div className="field"><label>Загрузчик</label><select className="select" value={createPackLoader} onChange={(e) => setCreatePackLoader(e.target.value as 'neoforge' | 'fabric')}>
                  <option value="fabric">Fabric</option>
                  <option value="neoforge">NeoForge</option>
                </select></div>
                <div className="form__footer"><button type="button" className="button button--primary" onClick={createPack} disabled={!createPackName.trim()}>Создать</button></div>
              </div>
            </div>
          )}

          {packs && packs.length > 0 && (
            <div className="card-grid">
              {packs.map((pack) => (
                <article key={pack.id} className="instance-card">
                  <div className="instance-card__top">
                    <div><h3>{pack.name}</h3><p className="muted">Minecraft {pack.minecraftVersion} · {pack.loaderType}</p></div>
                  </div>
                  <div className="instance-card__actions">
                    <button type="button" className="button button--primary button--sm" onClick={() => openPackDetail(pack.id)}>Открыть</button>
                  </div>
                </article>
              ))}
            </div>
          )}

          {packDetail && (
            <div className="modal-backdrop" onClick={() => !packInstallJob?.status || packInstallJob.status !== 'running' ? setPackDetail(null) : undefined}>
              <div className="modal modal--wide" onClick={(e) => e.stopPropagation()}>
                <div className="modal__header">
                  <h2>{packDetail.name}</h2>
                  <button type="button" className="button button--ghost button--sm" onClick={() => setPackDetail(null)} disabled={packInstallJob?.status === 'running'}>Закрыть</button>
                </div>
                <div className="modal__body">
                  <p className="muted">Minecraft {packDetail.minecraftVersion} · {packDetail.loaderType} · {packDetail.files.length} файлов</p>

                  {packInstallJob && packInstallJob.status !== 'done' && (
                    <div className="install-progress">
                      <div className="install-progress__bar">
                        <div className="install-progress__fill install-progress__fill--running" style={{ width: `${Math.max(0, Math.min(100, packInstallJob.percent))}%` }} />
                      </div>
                      <div className="install-progress__meta mono">
                        <span>{packInstallJob.stage}</span>
                        <span>{packInstallJob.done}/{packInstallJob.total}</span>
                      </div>
                    </div>
                  )}

                  <h3>Установка в конфигурацию</h3>
                  <div className="install-actions">
                    <select className="select" value={packInstallInstanceId} onChange={(e) => setPackInstallInstanceId(e.target.value)}>
                      <option value="">Выберите конфигурацию…</option>
                      {instances.filter((i) => i.game_type === 'minecraft_original' && i.loader_type === packDetail.loaderType && i.minecraft_version === packDetail.minecraftVersion).map((i) => (
                        <option key={i.id} value={i.id}>{i.name}</option>
                      ))}
                    </select>
                    <button type="button" className="button button--primary" disabled={!packInstallInstanceId || packInstallJob?.status === 'running'} onClick={installPack}>
                      {packInstallJob?.status === 'running' ? 'Установка…' : 'Установить сборку'}
                    </button>
                  </div>
                </div>
              </div>
            </div>
          )}
        </>
      )}
    </div>
  );
}
