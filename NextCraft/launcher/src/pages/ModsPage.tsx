import { useCallback, useEffect, useMemo, useState } from 'react';
import * as api from '../api';
import type {
  InstallState,
  Instance,
  ModrinthProject,
  ModrinthSearchHit,
  ModrinthVersion,
} from '../types';

const SORTS: { id: string; label: string }[] = [
  { id: 'relevance', label: 'По релевантности' },
  { id: 'downloads', label: 'По загрузкам' },
  { id: 'newest', label: 'Новые' },
  { id: 'updated', label: 'Обновлённые' },
];

function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

export default function ModsPage({ bare = false }: { bare?: boolean }) {
  const [instances, setInstances] = useState<Instance[]>([]);
  const [instanceId, setInstanceId] = useState('');
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState('relevance');
  const [offset, setOffset] = useState(0);
  const [hits, setHits] = useState<ModrinthSearchHit[] | null>(null);
  const [totalHits, setTotalHits] = useState(0);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);

  const [detail, setDetail] = useState<{ hit: ModrinthSearchHit; project: ModrinthProject | null } | null>(null);
  const [versions, setVersions] = useState<ModrinthVersion[] | null>(null);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [installJob, setInstallJob] = useState<InstallState | null>(null);

  const mcInstances = useMemo(
    () =>
      instances.filter(
        (i) =>
          i.game_type === 'minecraft_original' &&
          (i.loader_type === 'fabric' || i.loader_type === 'neoforge'),
      ),
    [instances],
  );

  const instance = mcInstances.find((i) => i.id === instanceId) ?? null;
  const mcVersion = instance?.minecraft_version ?? '';
  const loaderSlug = instance?.loader_type === 'fabric' ? 'fabric' : 'neoforge';

  useEffect(() => {
    api
      .listInstances()
      .then((list) => {
        setInstances(list);
        const first = list.find(
          (i) =>
            i.game_type === 'minecraft_original' &&
            (i.loader_type === 'fabric' || i.loader_type === 'neoforge'),
        );
        if (first) setInstanceId(first.id);
      })
      .catch((err) => setSearchError(String(err)));
  }, []);

  const runSearch = useCallback(
    (nextOffset: number) => {
      if (!instance) return;
      setSearching(true);
      setSearchError(null);
      api
        .modrinthSearch(query.trim(), mcVersion, loaderSlug, sort, 24, nextOffset)
        .then((result) => {
          setHits(result.hits);
          setTotalHits(result.totalHits);
          setOffset(nextOffset);
        })
        .catch((err) => setSearchError(String(err)))
        .finally(() => setSearching(false));
    },
    [instance, mcVersion, loaderSlug, query, sort],
  );

  useEffect(() => {
    if (instance) runSearch(0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [instanceId, sort]);

  const openDetail = (hit: ModrinthSearchHit) => {
    setDetail({ hit, project: null });
    setVersions(null);
    setDetailError(null);
    api
      .modrinthProject(hit.projectId)
      .then((project) => setDetail((prev) => (prev ? { ...prev, project } : prev)))
      .catch(() => {});
    api
      .modrinthProjectVersions(hit.projectId, mcVersion, loaderSlug)
      .then(setVersions)
      .catch((err) => setDetailError(String(err)));
  };

  const jobId = installJob?.status === 'running' ? installJob.job_id : null;
  useEffect(() => {
    if (!jobId) return;
    const timer = window.setInterval(() => {
      api
        .installStatus(jobId)
        .then((state) => {
          if (state) {
            setInstallJob(state);
            if (state.status !== 'running') setVersions(null);
          }
        })
        .catch(() => {});
    }, 1000);
    return () => window.clearInterval(timer);
  }, [jobId]);

  const handleInstall = (version: ModrinthVersion) => {
    if (!instance || !detail) return;
    setDetailError(null);
    api
      .startModInstall(instance.id, detail.hit.projectId, version.id)
      .then((id) => api.installStatus(id))
      .then((state) => state && setInstallJob(state))
      .catch((err) => setDetailError(String(err)));
  };

  const handleCancel = () => {
    if (installJob) api.cancelInstall(installJob.job_id).catch(() => {});
  };

  const installing = installJob?.status === 'running';

  return (
    <div className="page">
      {!bare && (
      <header className="page-header">
        <div>
          <h1>Каталог модов</h1>
          <p className="muted">Modrinth · только моды, совместимые с выбранной сборкой</p>
        </div>
      </header>
      )}

      {mcInstances.length === 0 ? (
        <div className="notice">
          Нет сборок с NeoForge или Fabric. Создайте сборку и установите загрузчик, чтобы использовать каталог модов.
        </div>
      ) : (
        <>
          <div className="install-actions">
            <select
              className="select"
              value={instanceId}
              onChange={(e) => setInstanceId(e.target.value)}
            >
              {mcInstances.map((i) => (
                <option key={i.id} value={i.id}>
                  {i.name} — Minecraft {i.minecraft_version} ·{' '}
                  {i.loader_type === 'fabric' ? 'Fabric' : 'NeoForge'}
                </option>
              ))}
            </select>
            <input
              className="input"
              placeholder="Поиск модов…"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && runSearch(0)}
            />
            <select className="select" value={sort} onChange={(e) => setSort(e.target.value)}>
              {SORTS.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.label}
                </option>
              ))}
            </select>
            <button type="button" className="button button--primary" onClick={() => runSearch(0)} disabled={searching || !instance}>
              {searching ? 'Поиск…' : 'Найти'}
            </button>
          </div>

          {searchError && <p className="notice notice--error">{searchError}</p>}

          {hits !== null && (
            <>
              <p className="muted">
                Найдено {totalHits} · показано {hits.length}
                {totalHits > offset + hits.length && (
                  <button
                    type="button"
                    className="button button--ghost button--sm"
                    style={{ marginLeft: 12 }}
                    onClick={() => runSearch(offset + 24)}
                    disabled={searching}
                  >
                    Ещё
                  </button>
                )}
              </p>
              <div className="card-grid">
                {hits.map((hit) => (
                  <button
                    key={hit.projectId}
                    type="button"
                    className="card instance-card"
                    onClick={() => openDetail(hit)}
                  >
                    <div className="instance-card__top">
                      {hit.iconUrl ? (
                        <img src={hit.iconUrl} alt="" className="mod-icon" />
                      ) : (
                        <div className="mod-icon mod-icon--empty">?</div>
                      )}
                      <div>
                        <div className="instance-card__title">{hit.title}</div>
                        <div className="muted">
                          {hit.author ?? 'unknown'} · {formatDownloads(hit.downloads)} загрузок
                        </div>
                      </div>
                    </div>
                    <p className="muted instance-card__desc">{hit.description}</p>
                    <div className="instance-card__badges">
                      {hit.categories.slice(0, 3).map((c) => (
                        <span key={c} className="badge badge--loader">
                          {c}
                        </span>
                      ))}
                    </div>
                  </button>
                ))}
              </div>
              {hits.length === 0 && <p className="muted">Ничего не найдено.</p>}
            </>
          )}
        </>
      )}

      {detail && (
        <div className="modal-backdrop" onClick={() => !installing && setDetail(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <div className="modal__header">
              <h2>{detail.project?.title ?? detail.hit.title}</h2>
              <button
                type="button"
                className="button button--ghost button--sm"
                onClick={() => setDetail(null)}
                disabled={installing}
              >
                Закрыть
              </button>
            </div>
            <div className="modal__body">
              <p className="muted">
                {detail.project?.description ?? detail.hit.description ?? ''}
              </p>
              {detail.project?.author && <p className="muted">Автор: {detail.project.author}</p>}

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
                      {installJob.done}/{installJob.total} · {Math.round(installJob.percent)}%
                    </span>
                  </div>
                  {installJob.error && <p className="notice notice--error">{installJob.error}</p>}
                  {installJob.result && <p className="notice notice--ok">{installJob.result}</p>}
                  {installJob.status === 'running' && (
                    <button type="button" className="button button--ghost button--sm" onClick={handleCancel}>
                      Отменить
                    </button>
                  )}
                </div>
              )}

              {detailError && <p className="notice notice--error">{detailError}</p>}

              {versions === null && !installJob && <p className="muted">Загрузка версий…</p>}
              {versions !== null && versions.length === 0 && (
                <p className="notice">Нет версий, совместимых с Minecraft {mcVersion} / {loaderSlug}.</p>
              )}
              {versions !== null && versions.length > 0 && (
                <div className="mod-versions">
                  {versions.slice(0, 15).map((v) => (
                    <div key={v.id} className="mod-version-row">
                      <div>
                        <strong>{v.name}</strong>
                        <span className="muted mono"> {v.versionNumber}</span>
                        <div className="muted">
                          {v.files.map((f) => f.filename).join(', ')}
                          {v.dependencies.filter((d) => d.dependencyType === 'required').length > 0 &&
                            ` · +${v.dependencies.filter((d) => d.dependencyType === 'required').length} зависимостей`}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="button button--primary button--sm"
                        disabled={installing}
                        onClick={() => handleInstall(v)}
                      >
                        Установить
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
