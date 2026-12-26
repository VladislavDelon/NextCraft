import { useCallback, useEffect, useMemo, useState } from 'react';
import * as api from '../api';
import type {
  InstallState,
  Instance,
  ModrinthProject,
  ModrinthSearchHit,
  ModrinthVersion,
  ResolvedInstall,
  View,
} from '../types';

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const SORTS: { id: string; label: string }[] = [
  { id: 'relevance', label: 'По релевантности' },
  { id: 'downloads', label: 'По загрузкам' },
  { id: 'follows', label: 'По подписчикам' },
  { id: 'newest', label: 'Новые' },
  { id: 'updated', label: 'Обновлённые' },
];

/** Curated Modrinth categories shown in the filter. */
const CATEGORIES: { id: string; label: string }[] = [
  { id: 'optimization', label: 'Оптимизация' },
  { id: 'performance', label: 'Производительность' },
  { id: 'shaders', label: 'Шейдеры' },
  { id: 'technology', label: 'Технологии' },
  { id: 'magic', label: 'Магия' },
  { id: 'worldgen', label: 'Генерация мира' },
  { id: 'new-biomes', label: 'Новые биомы' },
  { id: 'mobs', label: 'Мобы' },
  { id: 'equipment', label: 'Оружие и инструменты' },
  { id: 'building', label: 'Строительство' },
  { id: 'storage', label: 'Хранилища' },
  { id: 'adventure', label: 'Приключения' },
  { id: 'utility', label: 'Утилиты' },
  { id: 'decoration', label: 'Декор' },
  { id: 'management', label: 'Менеджмент' },
  { id: 'map', label: 'Карты' },
  { id: 'minimap', label: 'Мини-карты' },
  { id: 'gui', label: 'Интерфейс' },
  { id: 'social', label: 'Социальное' },
];

const LOADERS: { id: string; label: string }[] = [
  { id: '', label: 'Все загрузчики' },
  { id: 'fabric', label: 'Fabric' },
  { id: 'neoforge', label: 'NeoForge' },
  { id: 'forge', label: 'Forge' },
  { id: 'quilt', label: 'Quilt' },
];

function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

function formatBytes(n: number | null | undefined): string {
  if (!n) return '';
  if (n >= 1_048_576) return `${(n / 1_048_576).toFixed(1)} MB`;
  if (n >= 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${n} B`;
}

/** Loader slug used by an instance, or null when it cannot host mods. */
function instanceLoaderSlug(instance: Instance): string | null {
  if (instance.game_type !== 'minecraft_original') return null;
  if (instance.loader_type === 'fabric') return 'fabric';
  if (instance.loader_type === 'neoforge') return 'neoforge';
  return null;
}

function versionCompatible(
  version: ModrinthVersion,
  instance: Instance,
): boolean {
  const slug = instanceLoaderSlug(instance);
  if (!slug) return false;
  if (!version.loaders.includes(slug)) return false;
  const mc = instance.minecraft_version;
  return !mc || version.gameVersions.includes(mc);
}

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

interface Props {
  onNavigate?: (view: View, instance?: Instance | null) => void;
}

export default function ModsPage({ onNavigate }: Props) {
  const [instances, setInstances] = useState<Instance[]>([]);
  const [mcVersions, setMcVersions] = useState<string[]>([]);

  const [query, setQuery] = useState('');
  const [mcFilter, setMcFilter] = useState('');
  const [loaderFilter, setLoaderFilter] = useState('');
  const [category, setCategory] = useState('');
  const [sort, setSort] = useState('downloads');
  const [offset, setOffset] = useState(0);
  const [hits, setHits] = useState<ModrinthSearchHit[] | null>(null);
  const [totalHits, setTotalHits] = useState(0);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);

  const [detail, setDetail] = useState<{
    hit: ModrinthSearchHit;
    project: ModrinthProject | null;
  } | null>(null);
  const [versions, setVersions] = useState<ModrinthVersion[] | null>(null);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [installJob, setInstallJob] = useState<InstallState | null>(null);

  // Install flow state: chosen version → target instance → preview → confirm.
  const [installVersion, setInstallVersion] = useState<ModrinthVersion | null>(null);
  const [installInstanceId, setInstallInstanceId] = useState('');
  const [preview, setPreview] = useState<ResolvedInstall | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  useEffect(() => {
    api.listInstances().then(setInstances).catch(() => {});
    api
      .minecraftVersions()
      .then((v) => setMcVersions(v.slice(0, 12)))
      .catch(() => {});
  }, []);

  const runSearch = useCallback(
    (nextOffset: number) => {
      setSearching(true);
      setSearchError(null);
      api
        .modCatalogSearch({
          query: query.trim(),
          minecraftVersion: mcFilter || null,
          loader: loaderFilter || null,
          category: category || null,
          sort,
          limit: 24,
          offset: nextOffset,
        })
        .then((result) => {
          setHits(result.hits);
          setTotalHits(result.totalHits);
          setOffset(nextOffset);
        })
        .catch((err) => setSearchError(String(err)))
        .finally(() => setSearching(false));
    },
    [query, mcFilter, loaderFilter, category, sort],
  );

  useEffect(() => {
    runSearch(0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mcFilter, loaderFilter, category, sort]);

  const openDetail = (hit: ModrinthSearchHit) => {
    setDetail({ hit, project: null });
    setVersions(null);
    setDetailError(null);
    setInstallVersion(null);
    setPreview(null);
    api
      .modrinthProject(hit.projectId)
      .then((project) => setDetail((prev) => (prev ? { ...prev, project } : prev)))
      .catch(() => {});
    api
      .modrinthProjectVersionsAll(hit.projectId)
      .then(setVersions)
      .catch((err) => setDetailError(String(err)));
  };

  const closeDetail = () => {
    if (installJob?.status === 'running') return;
    setDetail(null);
    setInstallVersion(null);
    setPreview(null);
  };

  const compatibleInstances = useMemo(() => {
    if (!installVersion) return [];
    return instances.filter((i) => versionCompatible(installVersion, i));
  }, [instances, installVersion]);

  const moddedInstances = useMemo(
    () =>
      instances.filter(
        (i) => i.game_type === 'minecraft_original' && instanceLoaderSlug(i) !== null,
      ),
    [instances],
  );

  const pickVersion = (version: ModrinthVersion) => {
    setInstallVersion(version);
    setPreview(null);
    setInstallInstanceId('');
    const compat = instances.filter((i) => versionCompatible(version, i));
    if (compat.length === 1) setInstallInstanceId(compat[0].id);
  };

  const loadPreview = () => {
    if (!detail || !installVersion || !installInstanceId) return;
    setPreviewLoading(true);
    setDetailError(null);
    api
      .modInstallPreview(installInstanceId, detail.hit.projectId, installVersion.id)
      .then(setPreview)
      .catch((err) => setDetailError(String(err)))
      .finally(() => setPreviewLoading(false));
  };

  const confirmInstall = () => {
    if (!detail || !installVersion || !installInstanceId) return;
    setDetailError(null);
    api
      .startModInstall(installInstanceId, detail.hit.projectId, installVersion.id)
      .then((id) => api.installStatus(id))
      .then((state) => state && setInstallJob(state))
      .catch((err) => setDetailError(String(err)));
  };

  const jobId = installJob?.status === 'running' ? installJob.job_id : null;
  useEffect(() => {
    if (!jobId) return;
    const timer = window.setInterval(() => {
      api
        .installStatus(jobId)
        .then((state) => {
          if (state) setInstallJob(state);
        })
        .catch(() => {});
    }, 1000);
    return () => window.clearInterval(timer);
  }, [jobId]);

  const handleCancel = () => {
    if (installJob) api.cancelInstall(installJob.job_id).catch(() => {});
  };

  const installing = installJob?.status === 'running';
  const project = detail?.project ?? null;

  return (
    <div className="page page--wide">
      <header className="page-header">
        <div>
          <h1>Каталог модов</h1>
          <p className="muted">
            Modrinth · каталог доступен всегда — установки Minecraft не требуется.
            Установка мода — только в выбранную совместимую конфигурацию.
          </p>
        </div>
      </header>

      <div className="toolbar toolbar--wrap">
        <input
          className="input toolbar__search"
          placeholder="Поиск модов по названию…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && runSearch(0)}
        />
        <select
          className="select"
          value={mcFilter}
          onChange={(e) => setMcFilter(e.target.value)}
          title="Версия Minecraft"
        >
          <option value="">Все версии MC</option>
          {mcVersions.map((v) => (
            <option key={v} value={v}>
              Minecraft {v}
            </option>
          ))}
        </select>
        <select
          className="select"
          value={loaderFilter}
          onChange={(e) => setLoaderFilter(e.target.value)}
          title="Загрузчик"
        >
          {LOADERS.map((l) => (
            <option key={l.id} value={l.id}>
              {l.label}
            </option>
          ))}
        </select>
        <select
          className="select"
          value={category}
          onChange={(e) => setCategory(e.target.value)}
          title="Категория"
        >
          <option value="">Все категории</option>
          {CATEGORIES.map((c) => (
            <option key={c.id} value={c.id}>
              {c.label}
            </option>
          ))}
        </select>
        <select className="select" value={sort} onChange={(e) => setSort(e.target.value)} title="Сортировка">
          {SORTS.map((s) => (
            <option key={s.id} value={s.id}>
              {s.label}
            </option>
          ))}
        </select>
        <button
          type="button"
          className="button button--primary"
          onClick={() => runSearch(0)}
          disabled={searching}
        >
          {searching ? 'Поиск…' : 'Найти'}
        </button>
      </div>

      {searchError && <p className="notice notice--error">{searchError}</p>}

      {hits !== null && (
        <>
          <p className="muted">
            Найдено {totalHits.toLocaleString('ru-RU')} · показано {hits.length}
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
                className="card instance-card mod-card"
                onClick={() => openDetail(hit)}
              >
                <div className="instance-card__top">
                  {hit.iconUrl ? (
                    <img src={hit.iconUrl} alt="" className="mod-icon" loading="lazy" />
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
                  {hit.loaders.slice(0, 2).map((l) => (
                    <span key={l} className="badge badge--engine">
                      {l}
                    </span>
                  ))}
                </div>
              </button>
            ))}
          </div>
          {hits.length === 0 && !searching && (
            <div className="empty">
              <div className="empty__title">Ничего не найдено</div>
              <div className="empty__text">
                Попробуйте изменить запрос или сбросить фильтры. Каталог Modrinth
                доступен без установленных конфигураций.
              </div>
            </div>
          )}
        </>
      )}

      {detail && (
        <div className="modal-backdrop" onClick={closeDetail}>
          <div className="modal modal--wide" onClick={(e) => e.stopPropagation()}>
            <div className="modal__header">
              <div className="mod-detail__head">
                {project?.iconUrl || detail.hit.iconUrl ? (
                  <img
                    src={project?.iconUrl ?? detail.hit.iconUrl ?? ''}
                    alt=""
                    className="mod-icon mod-icon--lg"
                  />
                ) : (
                  <div className="mod-icon mod-icon--lg mod-icon--empty">?</div>
                )}
                <div>
                  <h2>{project?.title ?? detail.hit.title}</h2>
                  <p className="muted">
                    {project?.author ?? detail.hit.author ?? 'unknown'} ·{' '}
                    {formatDownloads(project?.downloads ?? detail.hit.downloads)} загрузок
                    {project?.followers ? ` · ${formatDownloads(project.followers)} подписчиков` : ''}
                  </p>
                </div>
              </div>
              <button
                type="button"
                className="button button--ghost button--sm"
                onClick={closeDetail}
                disabled={installing}
              >
                Закрыть
              </button>
            </div>
            <div className="modal__body">
              {project?.description && <p>{project.description}</p>}
              {project?.body && (
                <div className="mod-body">
                  <pre className="mod-body__text">{project.body.slice(0, 4000)}</pre>
                </div>
              )}

              <div className="mod-meta">
                {(project ?? detail.hit) && (
                  <a
                    className="badge badge--loader"
                    href={`https://modrinth.com/mod/${(project ?? detail.hit).slug}`}
                    target="_blank"
                    rel="noreferrer"
                  >
                    Страница на Modrinth ↗
                  </a>
                )}
                {project?.sourceUrl && (
                  <a
                    className="badge badge--loader"
                    href={project.sourceUrl}
                    target="_blank"
                    rel="noreferrer"
                  >
                    Исходный код ↗
                  </a>
                )}
                {(project?.categories ?? detail.hit.categories).slice(0, 8).map((c) => (
                  <span key={c} className="badge badge--loader">
                    {c}
                  </span>
                ))}
                {(project?.loaders ?? detail.hit.loaders).map((l) => (
                  <span key={l} className="badge badge--engine">
                    {l}
                  </span>
                ))}
                {(project?.gameVersions ?? detail.hit.gameVersions)
                  .slice(-8)
                  .map((v) => (
                    <span key={v} className="badge">
                      MC {v}
                    </span>
                  ))}
              </div>

              {project?.gallery && project.gallery.length > 0 && (
                <div className="mod-gallery">
                  {project.gallery.slice(0, 4).map((url) => (
                    <img key={url} src={url} alt="" loading="lazy" />
                  ))}
                </div>
              )}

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

              {installJob?.status === 'done' && (
                <p className="notice notice--ok">
                  {installJob.result ?? 'Мод установлен.'}
                </p>
              )}

              {detailError && <p className="notice notice--error">{detailError}</p>}

              {/* ---- Install flow ---- */}
              {!installing && installJob?.status !== 'done' && (
                <div className="mod-install">
                  <h3>Установить мод</h3>
                  {versions === null && <p className="muted">Загрузка версий…</p>}
                  {versions !== null && versions.length === 0 && (
                    <p className="notice">У проекта нет опубликованных версий.</p>
                  )}
                  {versions !== null && versions.length > 0 && (
                    <>
                      <div className="mod-versions">
                        {versions.slice(0, 12).map((v) => (
                          <div
                            key={v.id}
                            className={`mod-version-row ${installVersion?.id === v.id ? 'mod-version-row--active' : ''}`}
                          >
                            <div>
                              <strong>{v.name}</strong>
                              <span className="muted mono"> {v.versionNumber}</span>
                              <div className="muted">
                                {v.loaders.join(', ')} · MC{' '}
                                {v.gameVersions.slice(-3).join(', ')}
                                {v.datePublished &&
                                  ` · ${new Date(v.datePublished).toLocaleDateString('ru-RU')}`}
                              </div>
                              {v.changelog && (
                                <details className="mod-changelog">
                                  <summary className="muted">Что изменилось</summary>
                                  <pre className="mod-body__text">{v.changelog.slice(0, 2000)}</pre>
                                </details>
                              )}
                            </div>
                            <button
                              type="button"
                              className={`button button--sm ${installVersion?.id === v.id ? 'button--primary' : 'button--ghost'}`}
                              onClick={() => pickVersion(v)}
                            >
                              {installVersion?.id === v.id ? 'Выбрано' : 'Выбрать'}
                            </button>
                          </div>
                        ))}
                      </div>

                      {installVersion && (
                        <div className="mod-install__target">
                          <h4>Конфигурация для установки</h4>
                          {compatibleInstances.length === 0 ? (
                            <div className="notice">
                              Нет совместимых конфигураций для этой версии
                              {installVersion.loaders.length > 0 &&
                                ` (загрузчики: ${installVersion.loaders.join(', ')})`}
                              {installVersion.gameVersions.length > 0 &&
                                ` и Minecraft ${installVersion.gameVersions.slice(-3).join(', ')}`}
                              .
                              {moddedInstances.length === 0 && onNavigate && (
                                <button
                                  type="button"
                                  className="button button--primary button--sm"
                                  style={{ marginLeft: 10 }}
                                  onClick={() => onNavigate('new')}
                                >
                                  Создать конфигурацию
                                </button>
                              )}
                              {moddedInstances.length > 0 && onNavigate && (
                                <button
                                  type="button"
                                  className="button button--ghost button--sm"
                                  style={{ marginLeft: 10 }}
                                  onClick={() => onNavigate('profiles')}
                                >
                                  Открыть конфигурации
                                </button>
                              )}
                            </div>
                          ) : (
                            <>
                              <select
                                className="select"
                                value={installInstanceId}
                                onChange={(e) => {
                                  setInstallInstanceId(e.target.value);
                                  setPreview(null);
                                }}
                              >
                                <option value="">— выберите конфигурацию —</option>
                                {compatibleInstances.map((i) => (
                                  <option key={i.id} value={i.id}>
                                    {i.name} — Minecraft {i.minecraft_version} ·{' '}
                                    {i.loader_type}
                                    {i.status !== 'installed' ? ' (не установлена)' : ''}
                                  </option>
                                ))}
                              </select>
                              {installInstanceId && !preview && (
                                <button
                                  type="button"
                                  className="button button--ghost button--sm"
                                  onClick={loadPreview}
                                  disabled={previewLoading}
                                >
                                  {previewLoading ? 'Проверка…' : 'Проверить состав установки'}
                                </button>
                              )}
                            </>
                          )}
                        </div>
                      )}

                      {preview && installInstanceId && (
                        <div className="mod-preview">
                          <h4>Будет установлено</h4>
                          <ul className="mod-preview__list">
                            {preview.files.map((f) => (
                              <li key={f.file.filename}>
                                <strong>{f.version.name}</strong>
                                <span className="muted mono"> {f.file.filename}</span>
                                <span className="muted"> · {formatBytes(f.file.size)}</span>
                                {f.requiredBy.length > 0 && (
                                  <span className="muted"> (нужен для: {f.requiredBy.join(', ')})</span>
                                )}
                              </li>
                            ))}
                          </ul>
                          {preview.warnings.length > 0 && (
                            <div className="notice notice--warn">
                              {preview.warnings.map((w) => (
                                <div key={w.projectId}>{w.message}</div>
                              ))}
                            </div>
                          )}
                          <button
                            type="button"
                            className="button button--primary"
                            onClick={confirmInstall}
                          >
                            Установить {preview.files.length} файл(ов)
                          </button>
                        </div>
                      )}
                    </>
                  )}
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
