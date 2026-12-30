import { useCallback, useEffect, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import EmptyState from '../components/EmptyState';
import Ru from '../translate';
import { toastError, toastOk } from '../components/Toast';
import {
  addResourcePack,
  installResourcePack,
  searchResourcePacks,
  deleteResourcePack,
  getActiveInstance,
  listInstances,
  listResourcePacks,
  openResourcePacksFolder,
  type PackKind,
} from '../api';
import type { Instance, ModrinthSearchHit } from '../types';

const TEXTS = {
  resourcepacks: {
    title: 'Ресурспаки',
    one: 'Ресурспак',
    subtitle: 'Наборы текстур и звуков для выбранной конфигурации.',
    add: '+ Добавить ресурспак',
    search: 'Поиск ресурспаков…',
    hint: 'Пока нет. Выберите в каталоге ниже или добавьте свой .zip, затем включите в настройках игры.',
  },
  shaderpacks: {
    title: 'Шейдеры',
    one: 'Шейдер',
    subtitle: 'Освещение, тени и вода. Нужна сборка на NeoForge или Fabric: Iris установится сам.',
    add: '+ Добавить шейдер',
    search: 'Поиск шейдеров…',
    hint: 'Пока нет. Выберите в каталоге ниже или добавьте свой .zip, затем включите в настройках графики игры.',
  },
};

export default function ResourcePacksPage({ kind = 'resourcepacks' }: { kind?: PackKind }) {
  const text = TEXTS[kind];
  const [instances, setInstances] = useState<Instance[]>([]);
  const [instanceId, setInstanceId] = useState('');
  const [packs, setPacks] = useState<string[]>([]);
  const [query, setQuery] = useState('');
  const [hits, setHits] = useState<ModrinthSearchHit[] | null>(null);
  const [installing, setInstalling] = useState<string | null>(null);
  const mcVersion = instances.find((i) => i.id === instanceId)?.minecraft_version ?? null;

  const search = () => {
    if (!mcVersion) return;
    setHits(null);
    searchResourcePacks(kind, query.trim(), mcVersion)
      .then((result) => setHits(result.hits))
      .catch((err) => {
        setHits([]);
        toastError(String(err));
      });
  };
  useEffect(search, [mcVersion]);

  useEffect(() => {
    Promise.all([listInstances(), getActiveInstance()])
      .then(([list, active]) => {
        const games = list.filter((i) => i.game_type === 'minecraft_original' && (kind === 'resourcepacks' || i.loader_type !== 'vanilla'));
        setInstances(games);
        setInstanceId(games.find((i) => i.id === active?.id)?.id ?? games[0]?.id ?? '');
      })
      .catch((err) => toastError(String(err)));
  }, []);

  const refresh = useCallback(() => {
    if (!instanceId) return;
    listResourcePacks(kind, instanceId)
      .then(setPacks)
      .catch((err) => toastError(String(err)));
  }, [instanceId]);

  useEffect(refresh, [refresh]);

  const run = async (action: () => Promise<unknown>, message?: string) => {
    try {
      await action();
      if (message) toastOk(message);
      refresh();
    } catch (err) {
      toastError(String(err));
    }
  };

  const add = () =>
    run(async () => {
      const file = await openDialog({ multiple: false, filters: [{ name: text.one, extensions: ['zip'] }] });
      if (typeof file !== 'string') return;
      await addResourcePack(kind, instanceId, file);
      toastOk(`${text.one} добавлен`);
    });

  const install = async (hit: ModrinthSearchHit) => {
    setInstalling(hit.projectId);
    await run(() => installResourcePack(kind, instanceId, hit.projectId), `${text.one} «${hit.title}» установлен`);
    setInstalling(null);
  };

  return (
    <div className="page page--wide">
      <header className="page-header page-header--worlds">
        <div>
          <h1>{text.title}</h1>
          <p className="muted">{text.subtitle}</p>
        </div>
        <div className="page-header__actions">
          <button type="button" className="button button--ghost" disabled={!instanceId} onClick={() => run(() => openResourcePacksFolder(kind, instanceId))}>
            Открыть папку
          </button>
          <button type="button" className="button button--primary" disabled={!instanceId} onClick={add}>
            {text.add}
          </button>
        </div>
      </header>

      <div className="toolbar">
        <select className="select" value={instanceId} onChange={(e) => setInstanceId(e.target.value)} aria-label="Конфигурация">
          {instances.length === 0 && <option value="">Нет конфигураций</option>}
          {instances.map((i) => (
            <option key={i.id} value={i.id}>
              {i.name} (MC {i.minecraft_version ?? '?'})
            </option>
          ))}
        </select>
      </div>

      <div className="section-title">
        <h2>Установленные ({packs.length})</h2>
      </div>
      {packs.length === 0 ? (
        <p className="muted">{text.hint}</p>
      ) : (
        <div className="mods-grid">
          {packs.map((name) => (
            <article key={name} className="mod-tile mod-tile--static">
              <div className="mod-tile__body">
                <div className="mod-tile__title" title={name}>{name}</div>
              </div>
              <button
                type="button"
                className="button button--danger button--sm"
                onClick={() => run(() => deleteResourcePack(kind, instanceId, name), `${text.one} удалён`)}
              >
                Удалить
              </button>
            </article>
          ))}
        </div>
      )}

      <div className="section-title">
        <h2>Каталог Modrinth</h2>
      </div>
      <div className="toolbar">
        <input
          className="input toolbar__search"
          placeholder={text.search}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && search()}
        />
        <button type="button" className="button button--primary" onClick={search}>
          Найти
        </button>
      </div>
      {hits === null && mcVersion && <p className="muted">Загрузка…</p>}
      {hits?.length === 0 && <EmptyState title="Ничего не найдено" description="Попробуйте другой запрос." />}
      <div className="mods-grid">
        {hits?.map((hit) => (
          <article key={hit.projectId} className="mod-tile mod-tile--static">
            {hit.iconUrl ? <img src={hit.iconUrl} alt="" className="mod-icon" loading="lazy" /> : <div className="mod-icon mod-icon--empty">?</div>}
            <div className="mod-tile__body">
              <div className="mod-tile__title">{hit.title}</div>
              <div className="mod-tile__desc"><Ru text={hit.description} /></div>
              <div className="mod-tile__meta">{hit.downloads.toLocaleString('ru-RU')} загрузок</div>
            </div>
            <button type="button" className="button button--primary button--sm" disabled={installing !== null} onClick={() => install(hit)}>
              {installing === hit.projectId ? 'Загружается…' : 'Установить'}
            </button>
          </article>
        ))}
      </div>
    </div>
  );
}
