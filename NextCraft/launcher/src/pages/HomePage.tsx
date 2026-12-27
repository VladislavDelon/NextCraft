import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { IconPlay } from '../components/Icons';
import { toastError, toastOk } from '../components/Toast';
import {
  dataUsage,
  engineStatus,
  gameStats,
  gameStatus,
  launchEngineWorld,
  launchGame,
  listEngineWorlds,
  listInstances,
  listWorlds,
  startHealthCheck,
  stopGame,
} from '../api';
import type {
  DataUsage,
  EngineStatus,
  EngineWorld,
  GameStats,
  GameStatus,
  Instance,
  LoaderType,
  View,
  WorldInfo,
} from '../types';
import { formatBytes, formatDuration } from './WorldsPage';

interface Props {
  onNavigate: (view: View, instance?: Instance | null) => void;
}

interface LastLaunch {
  instanceId: string;
  name: string;
  at: number;
}

const LAST_KEY = 'nc:last_launch';
const LOADER_LABELS: Record<LoaderType, string> = {
  vanilla: 'Vanilla',
  neoforge: 'NeoForge',
  fabric: 'Fabric',
};

function readLastLaunch(): LastLaunch | null {
  try {
    const raw = localStorage.getItem(LAST_KEY);
    return raw ? (JSON.parse(raw) as LastLaunch) : null;
  } catch {
    return null;
  }
}

function recordLastLaunch(instance: Instance) {
  try {
    localStorage.setItem(
      LAST_KEY,
      JSON.stringify({ instanceId: instance.id, name: instance.name, at: Date.now() } satisfies LastLaunch),
    );
  } catch {
    /* ignore */
  }
}

function loaderLine(instance: Instance): string {
  if (instance.game_type === 'nextcraft_engine') return 'NextCraft Engine';
  const loader = instance.loader_type ? LOADER_LABELS[instance.loader_type] : '—';
  const lv = instance.loader_version ? ` ${instance.loader_version}` : '';
  return `Minecraft ${instance.minecraft_version ?? '—'} · ${loader}${lv}`;
}

function statusBadge(instance: Instance) {
  if (instance.status === 'installed') return { cls: 'badge--ok', text: 'Установлена' };
  if (instance.status === 'in_development') return { cls: 'badge--warn', text: 'В разработке' };
  return { cls: 'badge--status', text: 'Не установлена' };
}

export default function HomePage({ onNavigate }: Props) {
  const [instances, setInstances] = useState<Instance[] | null>(null);
  const [engine, setEngine] = useState<EngineStatus | null>(null);
  const [worlds, setWorlds] = useState<EngineWorld[]>([]);
  const [heroId, setHeroId] = useState<string | null>(null);
  const [game, setGame] = useState<GameStatus | null>(null);
  const [mcWorlds, setMcWorlds] = useState<WorldInfo[]>([]);
  const [stats, setStats] = useState<GameStats | null>(null);
  const [usage, setUsage] = useState<DataUsage | null>(null);
  const [busy, setBusy] = useState(false);
  const pollRef = useRef<number | null>(null);

  const mcInstances = useMemo(
    () => (instances ?? []).filter((i) => i.game_type === 'minecraft_original'),
    [instances],
  );

  const hero = useMemo(() => {
    if (mcInstances.length === 0) return null;
    if (heroId) {
      const found = mcInstances.find((i) => i.id === heroId);
      if (found) return found;
    }
    const last = readLastLaunch();
    if (last) {
      const found = mcInstances.find((i) => i.id === last.instanceId);
      if (found) return found;
    }
    return mcInstances.find((i) => i.status === 'installed') ?? mcInstances[0];
  }, [mcInstances, heroId]);

  const quickSlots = useMemo(() => {
    const sorted = [...mcInstances].sort((a, b) => b.updated_at.localeCompare(a.updated_at));
    return sorted.slice(0, 4);
  }, [mcInstances]);

  const refresh = useCallback(() => {
    listInstances()
      .then(setInstances)
      .catch((err) => toastError(String(err)));
    engineStatus().then(setEngine).catch(() => setEngine(null));
    listEngineWorlds().then(setWorlds).catch(() => setWorlds([]));
    listWorlds().then(setMcWorlds).catch(() => setMcWorlds([]));
    gameStats().then(setStats).catch(() => setStats(null));
    dataUsage().then(setUsage).catch(() => setUsage(null));
  }, []);

  useEffect(refresh, [refresh]);

  // Poll running state of the hero instance.
  const heroRunning = game?.running === true;
  useEffect(() => {
    if (!hero || hero.status !== 'installed') {
      setGame(null);
      return;
    }
    let alive = true;
    const tick = () => {
      gameStatus(hero.id)
        .then((s) => {
          if (alive && s) setGame(s);
        })
        .catch(() => {});
    };
    tick();
    pollRef.current = window.setInterval(tick, 2000);
    return () => {
      alive = false;
      if (pollRef.current !== null) window.clearInterval(pollRef.current);
    };
  }, [hero?.id, hero?.status]);

  const handlePlay = async () => {
    if (!hero) return;
    if (hero.status !== 'installed') {
      onNavigate('manage', hero);
      return;
    }
    setBusy(true);
    try {
      await launchGame(hero.id);
      recordLastLaunch(hero);
      toastOk(`Запущено: ${hero.name}`);
      const s = await gameStatus(hero.id);
      if (s) setGame(s);
    } catch (err) {
      toastError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleStop = async () => {
    if (!hero) return;
    try {
      await stopGame(hero.id);
      const s = await gameStatus(hero.id);
      if (s) setGame(s);
    } catch (err) {
      toastError(String(err));
    }
  };

  const handleEnginePlay = async () => {
    const world = worlds[0];
    if (!world) {
      onNavigate('engine');
      return;
    }
    try {
      await launchEngineWorld(world.name, world.renderDistance, world.backend);
      toastOk(`NextCraft Engine: мир «${world.name}»`);
    } catch (err) {
      toastError(String(err));
    }
  };

  const lastLaunch = readLastLaunch();
  const lastInstance = lastLaunch
    ? (instances ?? []).find((i) => i.id === lastLaunch.instanceId)
    : null;

  const recentWorlds = useMemo(
    () =>
      [...mcWorlds]
        .sort((a, b) => (b.last_saved_at ?? '').localeCompare(a.last_saved_at ?? ''))
        .slice(0, 4),
    [mcWorlds],
  );

  const runningCount = (stats?.running_sessions ?? 0) + (game?.running ? 1 : 0);
  const totalWorldBytes = mcWorlds.reduce((sum, w) => sum + w.size.total_bytes, 0);

  return (
    <div className="page page--wide">
      <header className="page-header">
        <div>
          <h1>Главная</h1>
          <p>Ваши игры NextCraft — выберите конфигурацию и запускайте.</p>
        </div>
        <div className="page-header__actions">
          <button
            type="button"
            className="button button--ghost"
            onClick={() => {
              startHealthCheck().catch(() => {});
              onNavigate('diagnostics');
            }}
          >
            Проверить систему
          </button>
          <button type="button" className="button button--ghost" onClick={() => onNavigate('settings')}>
            Настройки
          </button>
          <button type="button" className="button button--primary" onClick={() => onNavigate('new')}>
            Новая конфигурация
          </button>
        </div>
      </header>

      {hero ? (
        <section className="hero">
          <div className="hero__top">
            <div className="hero__game">
              <div className="hero__tag">
                {hero.game_type === 'nextcraft_engine' ? 'NextCraft Engine' : 'Minecraft Original'}
              </div>
              <h2 className="hero__title">{hero.name}</h2>
              <p className="hero__subtitle">{loaderLine(hero)}</p>
              <div className="hero__badges">
                {hero.loader_type && (
                  <span className="badge badge--loader">{LOADER_LABELS[hero.loader_type]}</span>
                )}
                {(() => {
                  const b = statusBadge(hero);
                  return <span className={`badge ${b.cls}`}>{b.text}</span>;
                })()}
                {heroRunning && <span className="badge badge--running">Запущена</span>}
              </div>
              <div className="hero__stats">
                <div className="hero__stat">
                  <span className="hero__stat-label">Память</span>
                  <span className="hero__stat-value">{hero.memory_settings.memory_mb} MB</span>
                </div>
                <div className="hero__stat">
                  <span className="hero__stat-label">Версия</span>
                  <span className="hero__stat-value mono">{hero.minecraft_version ?? 'engine'}</span>
                </div>
                <div className="hero__stat">
                  <span className="hero__stat-label">Последний запуск</span>
                  <span className="hero__stat-value">
                    {lastInstance && lastInstance.id === hero.id && lastLaunch
                      ? new Date(lastLaunch.at).toLocaleString('ru-RU', {
                          day: '2-digit',
                          month: '2-digit',
                          hour: '2-digit',
                          minute: '2-digit',
                        })
                      : lastLaunch && lastInstance
                        ? `${lastInstance.name}`
                        : '—'}
                  </span>
                </div>
              </div>
            </div>
            <div className="hero__actions">
              {mcInstances.length > 1 && (
                <select
                  className="select"
                  style={{ width: 'auto', minWidth: '180px' }}
                  value={hero.id}
                  onChange={(e) => setHeroId(e.target.value)}
                  aria-label="Выбрать конфигурацию"
                >
                  {mcInstances.map((i) => (
                    <option key={i.id} value={i.id}>
                      {i.name} — {loaderLine(i)}
                    </option>
                  ))}
                </select>
              )}
              {heroRunning ? (
                <>
                  <span className="badge badge--running" style={{ padding: '8px 14px', fontSize: '0.8rem' }}>
                    PID {game?.pid}
                  </span>
                  <button type="button" className="button button--danger button--lg" onClick={handleStop}>
                    Остановить
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  className="button button--primary hero__play"
                  onClick={handlePlay}
                  disabled={busy}
                >
                  <IconPlay size={15} />
                  {busy ? 'Запуск…' : hero.status === 'installed' ? 'Играть' : 'Установить и играть'}
                </button>
              )}
              <button
                type="button"
                className="button button--ghost"
                onClick={() => onNavigate('manage', hero)}
              >
                Управление
              </button>
            </div>
          </div>
        </section>
      ) : (
        <section className="hero">
          <div className="hero__game">
            <div className="hero__tag">Начало работы</div>
            <h2 className="hero__title">Создайте первую конфигурацию</h2>
            <p className="hero__subtitle">
              Vanilla, Fabric или NeoForge — или запустите NextCraft Engine без авторизации.
            </p>
          </div>
          <div className="hero__actions">
            <button type="button" className="button button--primary hero__play" onClick={() => onNavigate('new')}>
              <IconPlay size={15} />
              Новая конфигурация
            </button>
            <button type="button" className="button button--ghost" onClick={() => onNavigate('engine')}>
              NextCraft Engine
            </button>
          </div>
        </section>
      )}

      {quickSlots.length > 0 && (
        <>
          <h2 style={{ fontSize: '1rem', fontWeight: 700, margin: '0 0 14px' }}>Быстрый доступ</h2>
          <div className="quick-grid" style={{ marginBottom: '26px' }}>
            {quickSlots.map((instance) => {
              const b = statusBadge(instance);
              return (
                <button
                  key={instance.id}
                  type="button"
                  className="quick-card"
                  onClick={() => onNavigate('manage', instance)}
                >
                  <span className="quick-card__name">
                    {instance.name}
                    <span className={`badge ${b.cls}`}>{b.text}</span>
                  </span>
                  <span className="quick-card__meta">{loaderLine(instance)}</span>
                  <span className="quick-card__meta mono">{instance.memory_settings.memory_mb} MB RAM</span>
                </button>
              );
            })}
          </div>
        </>
      )}

      <div className="stat-cards" style={{ marginBottom: '26px' }}>
        <button type="button" className="stat-card stat-card--link" onClick={() => onNavigate('stats')}>
          <div className="stat-card__value">{formatDuration(stats?.total_play_seconds)}</div>
          <div className="stat-card__label">Время в играх</div>
        </button>
        <div className="stat-card">
          <div className="stat-card__value">{mcInstances.length}</div>
          <div className="stat-card__label">Конфигураций Minecraft</div>
        </div>
        <button type="button" className="stat-card stat-card--link" onClick={() => onNavigate('worlds')}>
          <div className="stat-card__value">{mcWorlds.length}</div>
          <div className="stat-card__label">Миров · {formatBytes(totalWorldBytes)}</div>
        </button>
        <div className="stat-card">
          <div className="stat-card__value">{usage ? formatBytes(usage.total_bytes) : '—'}</div>
          <div className="stat-card__label">Данные на диске</div>
        </div>
        <div className="stat-card">
          <div className="stat-card__value">{runningCount}</div>
          <div className="stat-card__label">Запущено сейчас</div>
        </div>
      </div>

      {recentWorlds.length > 0 && (
        <>
          <h2 style={{ fontSize: '1rem', fontWeight: 700, margin: '0 0 14px' }}>Последние миры</h2>
          <div className="quick-grid" style={{ marginBottom: '26px' }}>
            {recentWorlds.map((w) => (
              <button
                key={`${w.instance_id}/${w.world}`}
                type="button"
                className="quick-card"
                onClick={() => onNavigate('worlds')}
              >
                <span className="quick-card__name">{w.display_name}</span>
                <span className="quick-card__meta">
                  {w.profile_name} · {formatBytes(w.size.total_bytes)}
                </span>
                <span className="quick-card__meta">
                  {w.last_saved_at
                    ? `Сохранён ${new Date(w.last_saved_at).toLocaleDateString('ru-RU')}`
                    : '—'}
                </span>
              </button>
            ))}
          </div>
        </>
      )}

      <section className="engine-banner">
        <div className="engine-banner__icon">N</div>
        <div className="engine-banner__body">
          <div className="engine-banner__title">NextCraft Engine</div>
          <div className="engine-banner__desc">
            Собственный движок NextCraft — работает как гость, без Microsoft и интернета.
            {worlds.length > 0 ? ` ${worlds.length} мир(а) сохранено.` : ' Миров пока нет.'}
          </div>
        </div>
        <div className="hero__actions">
          {engine?.exeFound === false && (
            <span className="badge badge--warn">EXE не найден</span>
          )}
          {worlds.length > 0 && engine?.exeFound !== false && (
            <button type="button" className="button button--primary" onClick={handleEnginePlay}>
              <IconPlay size={14} />
              Играть
            </button>
          )}
          <button type="button" className="button button--ghost" onClick={() => onNavigate('engine')}>
            {worlds.length > 0 ? 'Миры' : 'Открыть'}
          </button>
        </div>
      </section>
    </div>
  );
}
