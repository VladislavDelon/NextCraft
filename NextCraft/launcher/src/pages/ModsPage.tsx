import { useEffect, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import * as api from '../api';
import { toastError, toastOk } from '../components/Toast';
import DeleteInstanceModal from '../components/DeleteInstanceModal';
import Ru from '../translate';
import type { InstallState, Instance, Modpack, ModpackSummary, ModrinthProject, ModrinthSearchHit, ModrinthVersion, InstalledMod } from '../types';
import { getActiveInstance } from '../api';

type ModsTab = 'catalog' | 'installed' | 'packs';

const TABS: { id: ModsTab; label: string }[] = [
  { id: 'catalog', label: 'Каталог' },
  { id: 'installed', label: 'Установленные' },
  { id: 'packs', label: 'Сборки' },
];

const LOADER_NAMES: Record<string, string> = {
  fabric: 'Fabric',
  neoforge: 'NeoForge',
  forge: 'Forge',
  quilt: 'Quilt',
  vanilla: 'Vanilla',
};

const MOD_CATEGORIES: [string, string][] = [
  ['', 'Все'],
  ['technology', 'Индустриальные'],
  ['decoration', 'Строительство и декор'],
  ['worldgen', 'Биомы и генерация мира'],
  ['game-mechanics', 'Интерактивные'],
  ['adventure', 'Приключения'],
  ['magic', 'Магия'],
  ['mobs', 'Мобы'],
  ['equipment', 'Оружие и броня'],
  ['food', 'Еда и фермы'],
  ['storage', 'Хранение'],
  ['transportation', 'Транспорт'],
  ['utility', 'Удобства'],
  ['optimization', 'Оптимизация'],
  ['library', 'Библиотеки'],
];

/** Popular add-ons that Modrinth does not list as dependencies. */
const COMPANIONS: Record<string, string[]> = {
  'xaeros-minimap': ['xaeros-world-map'],
  'xaeros-world-map': ['xaeros-minimap'],
  create: ['jei', 'create-connected', 'createdieselgenerators'],
  sodium: ['iris', 'lithium'],
  iris: ['sodium'],
  jei: ['jade'],
  jade: ['jei'],
};

interface RelatedMod {
  project: ModrinthProject;
  required: boolean;
}

function loaderLabel(loaders: string[]): string {
  return loaders.map((l) => LOADER_NAMES[l] ?? l).join(', ');
}

/** Проверяет, совместима ли версия мода с активной конфигурацией. */
function versionMatches(v: ModrinthVersion, inst: Instance | null): boolean {
  if (!inst?.minecraft_version) return false;
  const mcOk = v.gameVersions.includes(inst.minecraft_version);
  const loader = inst.loader_type;
  if (!loader || loader === 'vanilla') return mcOk;
  const loaderOk = v.loaders.includes(loader);
  return mcOk && loaderOk;
}

/** Сортировка версий: сначала совместимые с активной конфигурацией. */
function sortVersions(versions: ModrinthVersion[], inst: Instance | null): ModrinthVersion[] {
  return [...versions].sort((a, b) => {
    const am = versionMatches(a, inst) ? 1 : 0;
    const bm = versionMatches(b, inst) ? 1 : 0;
    if (am !== bm) return bm - am;
    const ad = a.datePublished ?? '';
    const bd = b.datePublished ?? '';
    return bd.localeCompare(ad);
  });
}

/** Короткий список версий MC для отображения. */
function mcVersionsLabel(gameVersions: string[]): string {
  if (gameVersions.length === 0) return '—';
  if (gameVersions.length <= 3) return gameVersions.join(', ');
  return `${gameVersions[0]} … ${gameVersions[gameVersions.length - 1]} (всего ${gameVersions.length})`;
}

function isModdable(i: Instance): boolean {
  return i.game_type === 'minecraft_original' && (i.loader_type === 'fabric' || i.loader_type === 'neoforge');
}

const PACK_CATALOG_VERSIONS = [
  '1.21.8', '1.21.7', '1.21.6', '1.21.5', '1.21.4', '1.21.3', '1.21.2',
  '1.21.1', '1.21', '1.20.6', '1.20.5', '1.20.4', '1.20.3', '1.20.2', '1.20.1',
];

function fmtDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

const PAGE_SIZE = 24;
// Modrinth does not return results beyond the first thousand.
const MAX_PAGES = 40;

export default function ModsPage() {
  const [tab, setTab] = useState<ModsTab>('catalog');
  const [instances, setInstances] = useState<Instance[]>([]);

  // Активный инстанс для автоматической фильтрации
  const [activeInstance, setActiveInstance] = useState<Instance | null>(null);

  // Catalog state
  const [query, setQuery] = useState('');
  const [mcFilter, setMcFilter] = useState('');
  const [loaderFilter, setLoaderFilter] = useState('');
  const [category, setCategory] = useState('');
  const [related, setRelated] = useState<RelatedMod[]>([]);
  const [hits, setHits] = useState<ModrinthSearchHit[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [page, setPage] = useState(0);
  const [totalHits, setTotalHits] = useState(0);
  const [detail, setDetail] = useState<{ hit: ModrinthSearchHit; project: ModrinthProject | null } | null>(null);
  const [versions, setVersions] = useState<ModrinthVersion[] | null>(null);
  const [versionsError, setVersionsError] = useState<string | null>(null);
  const [installJob, setInstallJob] = useState<InstallState | null>(null);
  const [installVersion, setInstallVersion] = useState<ModrinthVersion | null>(null);
  const [installInstanceId, setInstallInstanceId] = useState('');
  const [installError, setInstallError] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);

  // Ordering mods - selected mods for bulk install
  const [selectedMods, setSelectedMods] = useState<Set<string>>(new Set());
  const [bulkInstallJob, setBulkInstallJob] = useState<InstallState | null>(null);
  const [bulkError, setBulkError] = useState<string | null>(null);

  // Installed state
  const [selectedInstanceId, setSelectedInstanceId] = useState('');
  const [installedMods, setInstalledMods] = useState<InstalledMod[] | null>(null);
  const [ownQuery, setOwnQuery] = useState('');
  const [ownState, setOwnState] = useState('');
  const [ownCategory, setOwnCategory] = useState('');
  const [ownCategories, setOwnCategories] = useState<Record<string, string[]>>({});
  const [deleting, setDeleting] = useState<Instance | null>(null);
  // null while the check is running.
  const [conflicts, setConflicts] = useState<string[] | null>(null);
  const [conflictError, setConflictError] = useState(false);
  // The open mod in the chosen configuration; undefined while checking.
  const [present, setPresent] = useState<api.InstalledState | null | undefined>(null);
  const [view, setView] = useState(() => localStorage.getItem('nextcraft.modsView') ?? 'grid');
  const changeView = (next: string) => {
    localStorage.setItem('nextcraft.modsView', next);
    setView(next);
  };
  const viewToggle = (
    <div className="view-toggle">
      {[['grid', 'Блоками'], ['list', 'Списком']].map(([id, label]) => (
        <button key={id} type="button" className={`button button--sm ${view === id ? 'button--success' : 'button--ghost'}`} onClick={() => changeView(id)}>
          {label}
        </button>
      ))}
    </div>
  );
  const deleteMod = (mod: InstalledMod) => {
    api.deleteMod(selectedInstanceId, mod.fileName, mod.fileName)
      .then(() => refreshInstalled())
      .catch((err) => toastError(String(err)));
  };
  const checkLibraries = () => {
    api.repairMods(selectedInstanceId)
      .then((added) => {
        toastOk(added.length ? `Установлены библиотеки: ${added.join(', ')}` : 'Все нужные библиотеки на месте');
        refreshInstalled();
      })
      .catch((err) => toastError(String(err)));
  };
  const toggleMod = (mod: InstalledMod) => {
    api.setModEnabled(selectedInstanceId, mod.fileName, !mod.enabled)
      .then(() => refreshInstalled())
      .catch((err) => toastError(String(err)));
  };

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
  const [packCategoryFilter, setPackCategoryFilter] = useState('');
  const [createPackCategory, setCreatePackCategory] = useState('vanilla');

  // Modrinth modpack catalog
  const [catQuery, setCatQuery] = useState('');
  const [catMc, setCatMc] = useState('1.21.1');
  const [catLoader, setCatLoader] = useState<'any' | 'neoforge' | 'fabric' | 'vanilla'>('any');
  const [catSort, setCatSort] = useState('relevance');
  const [catHits, setCatHits] = useState<ModrinthSearchHit[] | null>(null);
  const [catBusy, setCatBusy] = useState(false);
  const [catInstalling, setCatInstalling] = useState<string | null>(null);

  useEffect(() => {
    api.listInstances().then(setInstances).catch(() => {});
    api.listModpacks().then(setPacks).catch(() => {});

    getActiveInstance()
      .then((inst) => {
        if (!inst) return;
        setActiveInstance(inst);
        if (isModdable(inst)) setInstallInstanceId(inst.id);
      })
      .catch(() => {});
  }, []);

  const moddable = instances.filter(isModdable);
  const target = moddable.find((i) => i.id === installInstanceId) ?? null;

  // Without an active configuration take the first one that accepts mods.
  useEffect(() => {
    if (!installInstanceId && moddable.length > 0) setInstallInstanceId(moddable[0].id);
  }, [instances, installInstanceId]);

  useEffect(() => {
    if (!target) return;
    setMcFilter(target.minecraft_version ?? '');
    setLoaderFilter(target.loader_type ?? '');
    setSelectedInstanceId(target.id);
  }, [target?.id]);

  const searchPackCatalog = () => {
    setCatBusy(true);
    api
      .modpackCatalogSearch(catQuery.trim(), catMc || null, catLoader, catSort, 24, 0)
      .then((result) => setCatHits(result.hits))
      .catch((err) => {
        setCatHits([]);
        toastError(String(err));
      })
      .finally(() => setCatBusy(false));
  };

  const installCatalogPack = (hit: ModrinthSearchHit) => {
    setCatInstalling(hit.projectId);
    api
      .downloadModrinthModpack(hit.projectId, catMc || null, catLoader === 'any' ? null : catLoader)
      .then((pack) => {
        toastOk(`Сборка «${pack.name}» загружена`);
        api.listModpacks().then(setPacks).catch(() => {});
        openPackDetail(pack.id);
      })
      .catch((err) => toastError(String(err)))
      .finally(() => setCatInstalling(null));
  };

  const chooseTarget = (id: string) => {
    setInstallInstanceId(id);
    setInstallJob(null);
    setInstallError(null);
  };

  // Catalog search
  const runSearch = (pageIndex = 0) => {
    setSearching(true);
    setPage(pageIndex);
    api.modCatalogSearch({
      query: query.trim(),
      minecraftVersion: mcFilter || null,
      loader: loaderFilter || null,
      category: category || null,
      sort: 'downloads',
      limit: PAGE_SIZE,
      offset: pageIndex * PAGE_SIZE,
    })
      .then((result) => {
        setHits(result.hits);
        setTotalHits(result.totalHits);
        document.querySelector('.main')?.scrollTo({ top: 0 });
        setSearching(false);
      })
      .catch(() => {
        setHits([]);
        setSearching(false);
      });
  };

  useEffect(() => { runSearch(); }, [mcFilter, loaderFilter, category]);

  const pageCount = Math.min(Math.ceil(totalHits / PAGE_SIZE), MAX_PAGES);
  const pager =
    pageCount > 1 ? (
      <div className="pager">
        <button type="button" className="button button--ghost button--sm" disabled={searching || page === 0} onClick={() => runSearch(page - 1)}>
          ← Назад
        </button>
        <span className="muted">
          Страница {page + 1} из {pageCount}
        </span>
        <button type="button" className="button button--ghost button--sm" disabled={searching || page + 1 >= pageCount} onClick={() => runSearch(page + 1)}>
          Вперёд →
        </button>
      </div>
    ) : null;

  // Open mod detail
  const openDetail = (hit: ModrinthSearchHit) => {
    setDetail({ hit, project: null });
    setVersions(null);
    setVersionsError(null);
    setInstallVersion(null);
    setInstallJob(null);
    setInstallError(null);
    api.modrinthProject(hit.projectId)
      .then((project) => setDetail((prev) => prev ? { ...prev, project } : prev))
      .catch(() => {});
    api.modrinthProjectVersionsAll(hit.projectId)
      .then((list) => {
        setVersions(list);
      })
      .catch((err) => {
        setVersionsError(`Не удалось загрузить список версий: ${err}`);
        setVersions([]);
      });
  };

  // Compatibility is checked against the configuration the mod goes into.
  const targetName = target ? `MC ${target.minecraft_version ?? '?'} · ${LOADER_NAMES[target.loader_type ?? ''] ?? '?'}` : '';
  const sortedVersions = versions ? sortVersions(versions, target) : null;
  const hasCompatible = sortedVersions?.some((v) => versionMatches(v, target)) ?? false;

  // Keep a compatible version selected when the list or the target changes.
  useEffect(() => {
    if (!versions) return;
    setInstallVersion(sortVersions(versions, target).find((v) => versionMatches(v, target)) ?? null);
  }, [versions, target?.id]);

  // Libraries of the chosen version and mods people usually add to it.
  useEffect(() => {
    setRelated([]);
    if (!detail || !installVersion) return;
    let alive = true;
    const ids = new Map<string, boolean>();
    for (const dep of installVersion.dependencies) {
      if (dep.projectId && (dep.dependencyType === 'required' || dep.dependencyType === 'optional')) {
        ids.set(dep.projectId, dep.dependencyType === 'required');
      }
    }
    for (const slug of COMPANIONS[detail.hit.slug] ?? []) ids.set(slug, false);
    Promise.all(
      [...ids].map(([id, required]) =>
        api.modrinthProject(id).then((project) => ({ project, required })).catch(() => null),
      ),
    ).then((list) => {
      if (alive) setRelated(list.filter((r): r is RelatedMod => r !== null));
    });
    return () => {
      alive = false;
    };
  }, [detail?.hit.projectId, installVersion?.id]);

  const openRelated = (p: ModrinthProject) =>
    openDetail({
      projectId: p.id,
      slug: p.slug,
      title: p.title,
      description: p.description,
      author: p.author,
      downloads: p.downloads,
      iconUrl: p.iconUrl,
      categories: p.categories,
      gameVersions: p.gameVersions,
      loaders: p.loaders,
    });

  useEffect(() => {
    setPresent(null);
    if (!detail || !installInstanceId) return;
    setPresent(undefined);
    let alive = true;
    api.installedMod(installInstanceId, detail.hit.projectId, detail.hit.slug)
      .then((state) => alive && setPresent(state))
      .catch(() => alive && setPresent(null));
    return () => {
      alive = false;
    };
  }, [detail?.hit.projectId, installInstanceId]);

  // Compare the chosen version with the mods already in the configuration.
  useEffect(() => {
    setConflicts(null);
    setConflictError(false);
    if (!detail || !installVersion || !installInstanceId) return;
    let alive = true;
    api.checkModConflicts(installInstanceId, detail.hit.projectId, installVersion.id)
      .then((list) => alive && setConflicts(list))
      .catch(() => alive && setConflictError(true));
    return () => {
      alive = false;
    };
  }, [detail?.hit.projectId, installVersion?.id, installInstanceId]);

  // Install mod
  const installing = starting || installJob?.status === 'running';
  const installMod = (version: ModrinthVersion) => {
    if (!detail || !installInstanceId) return;
    setInstallError(null);
    setInstallJob(null);
    setStarting(true);
    api.startModInstall(installInstanceId, detail.hit.projectId, version.id)
      .then((id) => api.installStatus(id))
      .then((state) => state && setInstallJob(state))
      .catch((err) => setInstallError(String(err)))
      .finally(() => setStarting(false));
  };

  const installLabel = () => {
    if (installing) return `Загружается… ${Math.round(installJob?.percent ?? 0)}%`;
    if (installJob?.status === 'done') return 'Установлено';
    return present ? 'Заменить версию' : 'Установить';
  };

  // Bulk install selected mods
  const bulkInstallMods = async () => {
    if (!installInstanceId || selectedMods.size === 0) return;
    setBulkError(null);

    const modsToInstall: { projectId: string; versionId: string }[] = [];
    const skipped: string[] = [];

    const bulkTarget = target;
    for (const projectId of selectedMods) {
      try {
        const list = await api.modrinthProjectVersionsAll(projectId);
        const compatible = sortVersions(list, bulkTarget).find((v) => versionMatches(v, bulkTarget));
        if (compatible) {
          modsToInstall.push({ projectId, versionId: compatible.id });
          const found = await api.checkModConflicts(installInstanceId, projectId, compatible.id).catch(() => []);
          const name = hits?.find((h) => h.projectId === projectId)?.title ?? projectId;
          if (found.length > 0) toastError(`«${name}» может вызвать ошибку: ${found.join('; ')}`);
        } else {
          skipped.push(projectId);
        }
      } catch {
        skipped.push(projectId);
      }
    }

    if (modsToInstall.length === 0) {
      setBulkError('Нет совместимых версий для выбранных модов');
      return;
    }

    if (skipped.length > 0) {
      const names = skipped.map((id) => hits?.find((h) => h.projectId === id)?.title ?? id);
      toastError(`Нет версии под эту конфигурацию, пропущены: ${names.join(', ')}`);
    }

    api.startBulkModInstall(installInstanceId, modsToInstall)
      .then((id) => api.installStatus(id))
      .then((state) => {
        if (state) setBulkInstallJob(state);
        setSelectedMods(new Set());
      })
      .catch((err) => setBulkError(String(err)));
  };

  // A finished install closes the mod window.
  useEffect(() => {
    if (installJob?.status !== 'done') return;
    toastOk(`Мод установлен: ${detail?.project?.title ?? detail?.hit.title ?? ''}`);
    setDetail(null);
    setInstallJob(null);
  }, [installJob?.status]);

  // Poll install job
  const jobId = installJob?.status === 'running' ? installJob.job_id : null;
  useEffect(() => {
    if (!jobId) return;
    const timer = window.setInterval(() => {
      api.installStatus(jobId).then((state) => state && setInstallJob(state)).catch(() => {});
    }, 1000);
    return () => window.clearInterval(timer);
  }, [jobId]);

  // Poll bulk install job
  const bulkJobId = bulkInstallJob?.status === 'running' ? bulkInstallJob.job_id : null;
  useEffect(() => {
    if (!bulkJobId) return;
    const timer = window.setInterval(() => {
      api.installStatus(bulkJobId).then((state) => state && setBulkInstallJob(state)).catch(() => {});
    }, 1000);
    return () => window.clearInterval(timer);
  }, [bulkJobId]);

  useEffect(() => {
    if (bulkInstallJob?.status === 'done') toastOk('Выбранные моды установлены');
    if (bulkInstallJob?.status === 'error') toastError(bulkInstallJob.error ?? 'Не удалось установить моды');
  }, [bulkInstallJob?.status, bulkInstallJob?.job_id]);

  // Installed mods refresh
  const refreshInstalled = () => {
    if (!selectedInstanceId) return;
    api.listInstanceMods(selectedInstanceId).then(setInstalledMods).catch(() => setInstalledMods(null));
    api.installedModCategories(selectedInstanceId).then(setOwnCategories).catch(() => setOwnCategories({}));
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
      category: createPackCategory as never,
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

  const CATEGORY_LABELS: Record<string, string> = {
    vanilla: 'Ванильные',
    fantasy: 'Фэнтезийные',
    industrial: 'Индустриальные',
    hardcore: 'Хардкорные',
    adventure: 'Приключенческие',
    technology: 'Технологические',
    magic: 'Магические',
    exploration: 'Исследовательские',
    other: 'Прочие',
  };

  const filteredPacks = packs?.filter((p) => !packCategoryFilter || (p.category ?? 'vanilla') === packCategoryFilter) ?? null;

  const shownMods = (installedMods ?? []).filter(
    (m) =>
      `${m.title} ${m.fileName}`.toLowerCase().includes(ownQuery.trim().toLowerCase()) &&
      (!ownState || m.enabled === (ownState === 'on')) &&
      (!ownCategory || ownCategories[m.fileName]?.includes(ownCategory)),
  );

  return (
    <div className="page page--wide">
      <header className="page-header page-header--mods">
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
          {target ? (
            <div className="notice notice--ok">
              Моды будут ставиться в <strong>{target.name}</strong>: Minecraft {target.minecraft_version ?? '?'} ·{' '}
              {LOADER_NAMES[target.loader_type ?? '']}. У каждой конфигурации своя папка модов.
            </div>
          ) : (
            <div className="notice">
              Нет конфигурации с Fabric или NeoForge. Создайте её в разделе «Игры», чтобы устанавливать моды.
            </div>
          )}
          <div className="chips">
            {MOD_CATEGORIES.map(([id, label]) => (
              <button key={id} type="button" className={`button button--sm ${category === id ? 'button--success' : 'button--ghost'}`} onClick={() => setCategory(id)}>
                {label}
              </button>
            ))}
          </div>
          <div className="toolbar toolbar--wrap">
            <input className="input toolbar__search" placeholder="Поиск модов…" value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && runSearch()} />
            <select className="select toolbar__target" aria-label="Конфигурация для установки" title="В какую конфигурацию ставить моды" value={installInstanceId} onChange={(e) => chooseTarget(e.target.value)}>
              {moddable.length === 0 && <option value="">Нет конфигураций с модами</option>}
              {moddable.map((i) => (
                <option key={i.id} value={i.id}>
                  {i.name} (MC {i.minecraft_version ?? '?'} · {LOADER_NAMES[i.loader_type ?? '']})
                </option>
              ))}
            </select>
            <select className="select" value={mcFilter} onChange={(e) => setMcFilter(e.target.value)}>
              <option value="">Все версии MC</option>
              <option value="1.21.1">1.21.1</option>
              <option value="1.21">1.21</option>
              <option value="1.20.6">1.20.6</option>
              <option value="1.20.4">1.20.4</option>
              <option value="1.20.1">1.20.1</option>
              <option value="1.19.2">1.19.2</option>
            </select>
            <select className="select" value={loaderFilter} onChange={(e) => setLoaderFilter(e.target.value)}>
              <option value="">Все загрузчики</option>
              <option value="fabric">Fabric</option>
              <option value="neoforge">NeoForge</option>
            </select>
            <button type="button" className="button button--primary" onClick={() => runSearch()} disabled={searching}>
              {searching ? 'Поиск…' : 'Найти'}
            </button>
          </div>

          {hits && (
            <>
              {selectedMods.size > 0 && (
                <div className="toolbar" style={{ marginBottom: 12 }}>
                  <span className="muted">Выбрано модов: {selectedMods.size}</span>
                  {bulkInstallJob && bulkInstallJob.status === 'running' ? (
                    <span className="muted">Установка: {bulkInstallJob.current} ({Math.round(bulkInstallJob.percent)}%)</span>
                  ) : (
                    <>
                      <button
                        type="button"
                        className="button button--primary"
                        onClick={bulkInstallMods}
                        disabled={!installInstanceId}
                      >
                        Установить выбранные ({selectedMods.size})
                      </button>
                      <button
                        type="button"
                        className="button button--ghost"
                        onClick={() => setSelectedMods(new Set())}
                      >
                        Очистить выбор
                      </button>
                    </>
                  )}
                  {bulkError && <span className="notice notice--error">{bulkError}</span>}
                </div>
              )}
              <div className="mods-bar">
                <span className="muted">Найдено: {totalHits.toLocaleString('ru-RU')}</span>
                {pager}
                {viewToggle}
              </div>
              <div className={view === 'list' ? 'mods-list' : 'mods-grid'}>
                {hits.map((hit) => {
                  const isCompatible =
                    !!target?.minecraft_version &&
                    (hit.gameVersions || []).includes(target.minecraft_version) &&
                    mcFilter === target.minecraft_version &&
                    loaderFilter === target.loader_type;
                  const isSelected = selectedMods.has(hit.projectId);
                  return (
                    <div key={hit.projectId} className="mod-tile" onClick={() => openDetail(hit)}>
                      <input
                        type="checkbox"
                        checked={isSelected}
                        onChange={() => {
                          const next = new Set(selectedMods);
                          if (isSelected) next.delete(hit.projectId);
                          else next.add(hit.projectId);
                          setSelectedMods(next);
                        }}
                        onClick={(e) => e.stopPropagation()}
                        title="Выбрать для установки"
                      />
                      {hit.iconUrl ? <img src={hit.iconUrl} alt="" className="mod-icon" loading="lazy" /> : <div className="mod-icon mod-icon--empty">?</div>}
                      <div className="mod-tile__body">
                        <div className="mod-tile__title">{hit.title}</div>
                        <div className="mod-tile__desc"><Ru text={hit.description} /></div>
                        <div className="mod-tile__meta">
                          <span>{hit.author ?? 'Неизвестный автор'} · {hit.downloads.toLocaleString('ru-RU')} загрузок</span>
                          {target?.minecraft_version && (
                            <span className={`badge ${isCompatible ? 'badge--ok' : 'badge--warn'}`} title={isCompatible ? 'Мод под вашу версию' : 'Проверьте версию'}>
                              {isCompatible ? `Подходит ${target.minecraft_version}` : 'Проверьте версию'}
                            </span>
                          )}
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
              {hits.length > 0 && <div className="mods-bar mods-bar--end">{pager}</div>}
              {hits.length === 0 && !searching && (
                <p className="muted">Ничего не найдено. Попробуйте изменить запрос или фильтры.</p>
              )}
            </>
          )}

          {detail && (
            <div className="modal-backdrop" onClick={() => !installing && setDetail(null)}>
              <div className="modal modal--wide" onClick={(e) => e.stopPropagation()}>
                <div className="modal__header">
                  <h2>
                    {detail.project?.title ?? detail.hit.title}
                    {present && <span className="badge badge--ok" style={{ marginLeft: 8 }}>Уже установлен</span>}
                    {conflicts && conflicts.length > 0 && <span className="badge badge--warn" style={{ marginLeft: 8 }}>Может вызвать ошибку</span>}
                  </h2>
                  <button type="button" className="button button--ghost button--sm" onClick={() => setDetail(null)} disabled={installing}>Закрыть</button>
                </div>
                <div className="modal__body">
                  {detail.project?.description && <p><Ru text={detail.project.description} /></p>}
                  <div className="mod-meta">
                    <a
                      className="badge badge--loader"
                      href={`https://modrinth.com/mod/${detail.project?.slug ?? detail.hit.slug}`}
                      onClick={(e) => {
                        e.preventDefault();
                        api.openUrl(e.currentTarget.href).catch((err) => toastError(String(err)));
                      }}
                    >
                      Modrinth ↗
                    </a>
                  </div>

                  {[true, false].map((required) => {
                    const list = related.filter((r) => r.required === required);
                    return list.length === 0 ? null : (
                      <div key={String(required)} className="related">
                        <strong>{required ? 'Установятся вместе с модом (без них не работает):' : 'Вместе с этим модом часто ставят:'}</strong>
                        <div className="related__list">
                          {list.map(({ project }) => (
                            <button key={project.id} type="button" className="button button--ghost button--sm" disabled={installing} onClick={() => openRelated(project)}>
                              {project.iconUrl && <img src={project.iconUrl} alt="" />}
                              {project.title}
                            </button>
                          ))}
                        </div>
                      </div>
                    );
                  })}

                  <div className="mod-install">
                    <h3>Установить мод</h3>
                    {versionsError && <div className="notice notice--error">{versionsError}</div>}
                    {versions === null && !versionsError && <p className="muted">Загрузка версий…</p>}
                    {versions && versions.length === 0 && !versionsError && (
                      <p className="muted">Для этого мода нет доступных версий на Modrinth.</p>
                    )}
                    {versions && versions.length > 0 && (
                      <>
                        <div className="field">
                          <label>Конфигурация для установки</label>
                          <select className="select" value={installInstanceId} disabled={installing} onChange={(e) => chooseTarget(e.target.value)}>
                            <option value="">Выберите конфигурацию…</option>
                            {instances.filter((i) => i.game_type === 'minecraft_original' && (i.loader_type === 'fabric' || i.loader_type === 'neoforge')).map((i) => (
                              <option key={i.id} value={i.id}>
                                {i.name} (MC {i.minecraft_version ?? '?'} · {i.loader_type})
                                {activeInstance?.id === i.id ? ' — активная' : ''}
                              </option>
                            ))}
                          </select>
                        </div>
                        {target && !hasCompatible && (
                          <div className="notice notice--error">
                            У этого мода нет версии для {targetName}. Выберите другую конфигурацию или другой мод.
                          </div>
                        )}
                        {present && (
                          <div className="notice notice--ok">
                            <strong>Этот мод уже установлен в «{target?.name}».</strong>{' '}
                            {!present.enabled
                              ? 'Сейчас он отключён: включите его на вкладке «Установленные».'
                              : present.versionId
                                ? 'Повторно ставить не нужно, но можно заменить версию.'
                                : 'Файл добавлен не из этого каталога: чтобы поставить другую версию, сначала удалите его.'}
                          </div>
                        )}
                        {installVersion &&
                          (conflictError ? (
                            <div className="notice">Не удалось проверить совместимость с вашими модами (нет связи).</div>
                          ) : conflicts === null ? (
                            <div className="notice">Проверяем совместимость с вашими модами…</div>
                          ) : conflicts.length > 0 ? (
                            <div className="notice notice--error">
                              <strong>Этот мод может вызвать ошибку:</strong>
                              {conflicts.map((c) => (
                                <div key={c}>• {c}</div>
                              ))}
                            </div>
                          ) : (
                            <div className="notice notice--ok">Известных конфликтов с вашими модами не найдено.</div>
                          ))}
                        <div className="mod-versions">
                          {sortedVersions?.slice(0, 12).map((v) => {
                            const match = versionMatches(v, target);
                            const outdated = match && v.id !== sortedVersions[0]?.id;
                            const chosen = installVersion?.id === v.id;
                            const current = present?.versionId === v.id;
                            // Installing over a disabled or unknown file would duplicate the mod.
                            const blocked = present === undefined || (!!present && (!present.enabled || !present.versionId));
                            const error = chosen ? installError ?? installJob?.error : null;
                            return (
                              <div key={v.id} className={`mod-version-row ${chosen ? 'mod-version-row--active' : ''}`}>
                                <div>
                                  <strong>{v.name}</strong>
                                  {' '}<span className="muted mono">{v.versionNumber}</span>
                                  {current && (
                                    <span className="badge badge--ok" style={{ marginLeft: 8 }}>Установлена</span>
                                  )}
                                  {target && (
                                    <span className={`badge ${!match ? 'badge--warn' : outdated ? 'badge--status' : 'badge--ok'}`} style={{ marginLeft: 8 }}>
                                      {!match ? `Не подходит для ${targetName}` : outdated ? 'Устаревшая версия' : `Мод под вашу версию ${target.minecraft_version}`}
                                    </span>
                                  )}
                                  <div className="muted">
                                    Загрузчик: {loaderLabel(v.loaders)} · Версии MC: {mcVersionsLabel(v.gameVersions)}
                                  </div>
                                  {chosen && installing && (
                                    <div className="install-progress__bar">
                                      <div className="install-progress__fill install-progress__fill--running" style={{ width: `${Math.max(0, Math.min(100, installJob?.percent ?? 0))}%` }} />
                                    </div>
                                  )}
                                  {chosen && !installInstanceId && <div className="muted">Сначала выберите конфигурацию выше.</div>}
                                  {error && <div className="notice notice--error">{error}</div>}
                                </div>
                                {current ? (
                                  <button type="button" className="button button--ghost button--sm" disabled>
                                    Установлено
                                  </button>
                                ) : !match ? (
                                  <button type="button" className="button button--ghost button--sm" disabled>
                                    Выбрать
                                  </button>
                                ) : chosen ? (
                                  <button type="button" className="button button--primary button--sm" disabled={!installInstanceId || installing || blocked || installJob?.status === 'done'} onClick={() => installMod(v)}>
                                    {installLabel()}
                                  </button>
                                ) : (
                                  <button type="button" className="button button--ghost button--sm" disabled={installing} onClick={() => { setInstallVersion(v); setInstallJob(null); setInstallError(null); }}>
                                    Выбрать
                                  </button>
                                )}
                              </div>
                            );
                          })}
                        </div>
                      </>
                    )}
                  </div>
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
                <option key={i.id} value={i.id}>{i.name} (MC {i.minecraft_version ?? '?'})</option>
              ))}
            </select>
            <button type="button" className="button button--ghost button--sm" disabled={!selectedInstanceId} onClick={checkLibraries}>
              Проверить библиотеки
            </button>
            <button
              type="button"
              className="button button--danger button--sm"
              disabled={!instances.some((i) => i.id === selectedInstanceId)}
              onClick={() => setDeleting(instances.find((i) => i.id === selectedInstanceId) ?? null)}
            >
              Удалить конфигурацию
            </button>
            {viewToggle}
          </div>
          {selectedInstanceId && installedMods && (
            <>
              <div className="toolbar">
                <input className="input toolbar__search" placeholder="Поиск по моим модам…" value={ownQuery} onChange={(e) => setOwnQuery(e.target.value)} />
                <select className="select" aria-label="Категория" value={ownCategory} onChange={(e) => setOwnCategory(e.target.value)}>
                  {MOD_CATEGORIES.map(([id, label]) => (
                    <option key={id} value={id}>{id ? label : 'Все категории'}</option>
                  ))}
                </select>
                <select className="select" aria-label="Состояние" value={ownState} onChange={(e) => setOwnState(e.target.value)}>
                  <option value="">Все моды</option>
                  <option value="on">Включённые</option>
                  <option value="off">Отключённые</option>
                </select>
              </div>
              <p className="muted">
                Всего модов: {installedMods.length} · включено: {installedMods.filter((m) => m.enabled).length} · показано: {shownMods.length}
              </p>
            </>
          )}
          {deleting && (
            <DeleteInstanceModal
              instance={deleting}
              onClose={() => setDeleting(null)}
              onDeleted={() => {
                setDeleting(null);
                setInstalledMods(null);
                setSelectedInstanceId('');
                if (deleting.id === installInstanceId) setInstallInstanceId('');
                api.listInstances().then(setInstances).catch(() => {});
              }}
            />
          )}
          {selectedInstanceId && installedMods ? (
            <div className={view === 'list' ? 'mods-list' : 'mods-grid'}>
              {shownMods.map((mod) => (
                <article key={mod.fileName} className="mod-tile mod-tile--static">
                  <div className="mod-tile__body">
                    <div className="mod-tile__title">{mod.title || mod.fileName}</div>
                    <div className="mod-tile__desc mono">{mod.fileName}</div>
                  </div>
                  <span className={`badge ${mod.enabled ? 'badge--ok' : 'badge--warn'}`}>{mod.enabled ? 'Включён' : 'Отключён'}</span>
                  <button type="button" className="button button--ghost button--sm" onClick={() => toggleMod(mod)}>
                    {mod.enabled ? 'Отключить' : 'Включить'}
                  </button>
                  <button type="button" className="button button--danger button--sm" onClick={() => deleteMod(mod)}>
                    Удалить
                  </button>
                </article>
              ))}
              {installedMods.length === 0 && <p className="muted">Моды не установлены.</p>}
            </div>
          ) : (
            <p className="muted">Выберите конфигурацию для просмотра установленных модов.</p>
          )}
        </>
      )}

      {tab === 'packs' && (
        <>
          <div className="panel" style={{ marginBottom: 16 }}>
            <h2 style={{ margin: '0 0 4px' }}>Каталог сборок Modrinth</h2>
            <p className="muted" style={{ margin: '0 0 12px' }}>
              Готовые сборки — «Скачать» импортирует .mrpack в «Мои сборки», дальше создаётся конфигурация.
            </p>
            <div className="install-actions" style={{ flexWrap: 'wrap' }}>
              <input
                className="input"
                style={{ minWidth: '200px', flex: '1 1 200px' }}
                placeholder="Поиск сборок…"
                value={catQuery}
                onChange={(e) => setCatQuery(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && searchPackCatalog()}
              />
              <select className="select" value={catMc} onChange={(e) => setCatMc(e.target.value)}>
                <option value="">Minecraft: любая</option>
                {PACK_CATALOG_VERSIONS.map((v) => (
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
              <button type="button" className="button button--primary" onClick={searchPackCatalog} disabled={catBusy}>
                {catBusy ? 'Поиск…' : 'Найти'}
              </button>
            </div>
            {catHits !== null && catHits.length === 0 && (
              <p className="muted">Ничего не найдено — попробуйте другую версию или загрузчик.</p>
            )}
            {catHits !== null && catHits.length > 0 && (
              <div className="card-grid" style={{ marginTop: 12 }}>
                {catHits.map((hit) => (
                  <article key={hit.projectId} className="instance-card">
                    <div className="instance-card__top">
                      {hit.iconUrl ? (
                        <img src={hit.iconUrl} alt="" width={40} height={40} style={{ borderRadius: 8 }} />
                      ) : (
                        <div style={{ width: 40, height: 40, borderRadius: 8, background: 'var(--bg-soft)' }} />
                      )}
                      <div>
                        <h3>{hit.title}</h3>
                        <p className="muted">
                          {hit.author ?? 'unknown'} · {fmtDownloads(hit.downloads)} загрузок
                          {hit.loaders.length > 0 ? ` · ${loaderLabel(hit.loaders)}` : ''}
                        </p>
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
                  </article>
                ))}
              </div>
            )}
          </div>

          <h2>Мои сборки</h2>
          <div className="toolbar" style={{ marginBottom: 16 }}>
            <button type="button" className="button button--ghost" onClick={importPack}>Импорт .mrpack</button>
            <button type="button" className="button button--primary" onClick={() => setShowCreatePack((v) => !v)}>{showCreatePack ? 'Отмена' : 'Новая сборка'}</button>
            <select className="select" value={packCategoryFilter} onChange={(e) => setPackCategoryFilter(e.target.value)}>
              <option value="">Все категории</option>
              {Object.entries(CATEGORY_LABELS).map(([id, label]) => (
                <option key={id} value={id}>{label}</option>
              ))}
            </select>
          </div>

          {showCreatePack && (
            <div className="panel" style={{ marginBottom: 16 }}>
              <div className="settings-list">
                <div className="field"><label>Название</label><input className="input" value={createPackName} onChange={(e) => setCreatePackName(e.target.value)} /></div>
                <div className="field"><label>Описание</label><input className="input" value={createPackDesc} onChange={(e) => setCreatePackDesc(e.target.value)} /></div>
                <div className="field"><label>Версия Minecraft</label><input className="input" value={createPackMc} onChange={(e) => setCreatePackMc(e.target.value)} /></div>
                <div className="field"><label>Загрузчик</label><select className="select" value={createPackLoader} onChange={(e) => setCreatePackLoader(e.target.value as 'neoforge' | 'fabric')}>
                  <option value="fabric">Fabric</option>
                  <option value="neoforge">NeoForge</option>
                </select></div>
                <div className="field"><label>Категория</label><select className="select" value={createPackCategory} onChange={(e) => setCreatePackCategory(e.target.value)}>
                  {Object.entries(CATEGORY_LABELS).map(([id, label]) => (
                    <option key={id} value={id}>{label}</option>
                  ))}
                </select></div>
                <div className="form__footer"><button type="button" className="button button--primary" onClick={createPack} disabled={!createPackName.trim()}>Создать</button></div>
              </div>
            </div>
          )}

          {filteredPacks && filteredPacks.length > 0 && (
            <div className="card-grid">
              {filteredPacks.map((pack) => (
                <article key={pack.id} className="instance-card">
                  <div className="instance-card__top">
                    <div>
                      <h3>{pack.name}</h3>
                      <p className="muted">Minecraft {pack.minecraftVersion} · {pack.loaderType}</p>
                    </div>
                    <span className="badge badge--loader">{CATEGORY_LABELS[pack.category ?? 'vanilla'] ?? 'Ванильные'}</span>
                  </div>
                  <div className="instance-card__actions">
                    <button type="button" className="button button--primary button--sm" onClick={() => openPackDetail(pack.id)}>Открыть</button>
                  </div>
                </article>
              ))}
            </div>
          )}
          {filteredPacks && filteredPacks.length === 0 && (
            <p className="muted">Сборок в этой категории пока нет.</p>
          )}

          {packDetail && (
            <div className="modal-backdrop" onClick={() => packInstallJob?.status !== 'running' && setPackDetail(null)}>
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
