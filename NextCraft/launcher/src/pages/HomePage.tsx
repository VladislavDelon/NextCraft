import { useEffect, useMemo, useRef, useState } from 'react';
import {
  IconBell,
  IconCalendar,
  IconCube,
  IconDatabase,
  IconFolder,
  IconGamepad,
  IconGlobe,
  IconMore,
  IconPlay,
  IconRefresh,
  IconRocket,
  IconSliders,
} from '../components/Icons';
import { toastError, toastOk, useToastHistory } from '../components/Toast';
import LaunchTimer from '../components/LaunchTimer';
import {
  dataUsage,
  gameStats,
  gameStatus,
  launchGame,
  listInstances,
  listWorlds,
  openInstanceFolder,
  openUrl,
  stopGame,
} from '../api';
import type {
  DataUsage,
  GameStats,
  GameStatus,
  Instance,
  LoaderType,
  View,
  WorldInfo,
} from '../types';
import { formatBytes, formatDuration } from './WorldsPage';
import { ServerCards } from './ServersPage';
import { NEWS } from '../servers';
import { frontendCache, useCachedAsync } from '../hooks/useCache';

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
  const [heroId, setHeroId] = useState<string | null>(null);
  const [game, setGame] = useState<GameStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const pollRef = useRef<number | null>(null);
  const [reload, setReload] = useState(0);
  const [showNotifications, setShowNotifications] = useState(false);
  const notifications = useToastHistory();
  const [seenId, setSeenId] = useState(0);

  // Cached data fetching with useCachedAsync
  const { data: instances } = useCachedAsync<Instance[]>(
    'home_instances',
    () => listInstances().catch((err) => { toastError(String(err)); return []; }),
    30000,
    [reload]
  );

  const { data: mcWorlds } = useCachedAsync<WorldInfo[]>(
    'home_worlds',
    () => listWorlds().catch(() => []),
    20000,
    [reload]
  );

  const { data: stats } = useCachedAsync<GameStats | null>(
    'home_stats',
    () => gameStats().catch(() => null),
    60000,
    [reload]
  );

  const { data: usage } = useCachedAsync<DataUsage | null>(
    'home_usage',
    () => dataUsage().catch(() => null),
    60000,
    [reload]
  );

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
    return sorted.slice(0, 3);
  }, [mcInstances]);

  // Poll running state of the hero instance - only if hero exists and is installed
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

  const [launchT0, setLaunchT0] = useState<number | null>(null);

  const handlePlay = async () => {
    if (!hero) return;
    if (hero.status !== 'installed') {
      onNavigate('manage', hero);
      return;
    }
    setBusy(true);
    setLaunchT0(Date.now());
    try {
      await launchGame(hero.id);
      recordLastLaunch(hero);
      toastOk(`Запущено: ${hero.name}`);
      const s = await gameStatus(hero.id);
      if (s) setGame(s);
    } catch (err) {
      setLaunchT0(null);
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

  const refreshHome = () => {
    ['home_instances', 'home_worlds', 'home_stats', 'home_usage'].forEach((key) => frontendCache.invalidate(key));
    setReload((n) => n + 1);
  };

  const openFolder = () => {
    if (hero) openInstanceFolder(hero.id).catch((err) => toastError(String(err)));
  };

  const lastLaunch = readLastLaunch();
  const lastInstance = lastLaunch
    ? (instances ?? []).find((i) => i.id === lastLaunch.instanceId)
    : null;

  const recentWorlds = useMemo(
    () =>
      [...(mcWorlds ?? [])]
        .sort((a, b) => (b.last_saved_at ?? '').localeCompare(a.last_saved_at ?? ''))
        .slice(0, 3),
    [mcWorlds],
  );

  const runningCount = (stats?.running_sessions ?? 0) + (game?.running ? 1 : 0);
  const totalWorldBytes = mcWorlds?.reduce((sum, w) => sum + w.size.total_bytes, 0) ?? 0;

  const unread = notifications.length > 0 && notifications[0].id > seenId;
  const stat = (icon: JSX.Element, value: string | number, label: string, view?: View) => (
    <button type="button" className="stat-card stat-card--icon" disabled={!view} onClick={() => view && onNavigate(view)}>
      {icon}
      <span>
        <span className="stat-card__value">{value}</span>
        <span className="stat-card__label">{label}</span>
      </span>
    </button>
  );

  return (
    <div className="page page--wide">
      <header className="home-header">
        <div>
          <h1>Главная</h1>
          <p className="muted">Ваши игры NextCraft — выберите конфигурацию и запускайте.</p>
        </div>
        <div className="page-header__actions">
          <div className="notifications">
            <button
              type="button"
              className="icon-button"
              aria-label="Уведомления"
              title="Уведомления"
              onClick={() => {
                setShowNotifications((v) => !v);
                setSeenId(notifications[0]?.id ?? 0);
              }}
            >
              <IconBell />
              {unread && <span className="notifications__dot" />}
            </button>
            {showNotifications && (
              <div className="notifications__list">
                <p className="notifications__title">Уведомления</p>
                {notifications.length === 0 && (
                  <p className="muted">Новых уведомлений нет — все события лаунчера будут появляться здесь.</p>
                )}
                {notifications.map((n) => (
                  <p key={n.id} className="notifications__item">{n.text}</p>
                ))}
              </div>
            )}
          </div>
          <button
            type="button"
            className="button button--lg"
            title="nextcraft-api.vladdelon2-0.workers.dev"
            onClick={() => openUrl('https://nextcraft-api.vladdelon2-0.workers.dev/').catch((err) => toastError(String(err)))}
          >
            <IconGlobe size={16} /> Сайт
          </button>
          <button type="button" className="button button--primary button--lg" onClick={() => onNavigate('new')}>
            + Новая конфигурация
          </button>
        </div>
      </header>

      {hero ? (
        <section className="hero">
          <div className="hero__tools">
            <button type="button" className="icon-button" title="Обновить" aria-label="Обновить" onClick={refreshHome}>
              <IconRefresh />
            </button>
            <button type="button" className="icon-button" title="Открыть папку" aria-label="Открыть папку" onClick={openFolder}>
              <IconFolder />
            </button>
            <button type="button" className="icon-button" title="Управление" aria-label="Управление" onClick={() => onNavigate('manage', hero)}>
              <IconMore />
            </button>
          </div>
          <div className="hero__game">
            <div className="hero__tag">Minecraft Original</div>
            <h2 className="hero__title">{hero.name}</h2>
            <p className="hero__subtitle">{loaderLine(hero)}</p>
            <div className="hero__badges">
              {hero.loader_type && <span className="badge badge--loader">{LOADER_LABELS[hero.loader_type]}</span>}
              <span className={`badge ${statusBadge(hero).cls}`}>{statusBadge(hero).text}</span>
              {heroRunning && <span className="badge badge--running">Запущена · PID {game?.pid}</span>}
            </div>
            <div className="hero__stats">
              <span title="Память">
                <IconDatabase size={15} /> {(hero.memory_settings.memory_mb / 1024).toFixed(1)} ГБ
              </span>
              <span title="Версия">
                <IconCube size={15} /> {hero.minecraft_version ?? '—'}
              </span>
              <span title="Последний запуск">
                <IconCalendar size={15} />{' '}
                {lastLaunch && lastInstance?.id === hero.id
                  ? new Date(lastLaunch.at).toLocaleString('ru-RU', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' })
                  : '—'}
              </span>
            </div>
          </div>
          <div className="hero__actions">
            <select className="select" value={hero.id} onChange={(e) => setHeroId(e.target.value)} aria-label="Выбрать конфигурацию">
              {mcInstances.map((i) => (
                <option key={i.id} value={i.id}>
                  {i.name} — {loaderLine(i)}
                </option>
              ))}
            </select>
            <LaunchTimer status={game} sinceMs={launchT0} />
            {heroRunning ? (
              <button type="button" className="button button--danger button--lg" onClick={handleStop}>
                Остановить
              </button>
            ) : (
              <button type="button" className="button button--primary hero__play" onClick={handlePlay} disabled={busy}>
                <IconPlay size={15} />
                {busy ? 'Запуск…' : hero.status === 'installed' ? 'Играть' : 'Установить и играть'}
              </button>
            )}
            <button type="button" className="button button--ghost button--lg" onClick={() => onNavigate('manage', hero)}>
              <IconSliders size={16} />
              Управление
            </button>
          </div>
        </section>
      ) : (
        <section className="hero">
          <div className="hero__game">
            <div className="hero__tag">Начало работы</div>
            <h2 className="hero__title">Создайте первую конфигурацию</h2>
            <p className="hero__subtitle">Vanilla, Fabric или NeoForge — изолированные конфигурации с модами.</p>
          </div>
          <div className="hero__actions">
            <button type="button" className="button button--primary hero__play" onClick={() => onNavigate('new')}>
              <IconPlay size={15} />
              Новая конфигурация
            </button>
          </div>
        </section>
      )}

      <div className="section-title">
        <h2>Серверы NextCraft</h2>
        <button type="button" className="link-button" onClick={() => onNavigate('servers')}>
          Все серверы →
        </button>
      </div>
      <ServerCards />

      <div className="section-title">
        <h2>Новости</h2>
      </div>
      <div className="news-list">
        {NEWS.map((item) => (
          <article key={item.title} className="news-item">
            <strong>{item.title}</strong>
            <p className="muted">{item.text}</p>
          </article>
        ))}
      </div>

      {quickSlots.length > 0 && (
        <>
          <div className="section-title">
            <h2>Быстрый доступ</h2>
            <button type="button" className="link-button" onClick={() => onNavigate('worlds')}>
              Все конфигурации →
            </button>
          </div>
          <div className="quick-grid">
            {quickSlots.map((instance) => {
              const b = statusBadge(instance);
              const icon = instance.loader_type === 'vanilla' ? 'grass' : instance.loader_type === 'fabric' ? 'fabric' : 'gear';
              return (
                <button
                  key={instance.id}
                  type="button"
                  className={`quick-card quick-card--row ${hero?.id === instance.id ? 'quick-card--active' : ''}`}
                  onClick={() => onNavigate('manage', instance)}
                >
                  <img src={`/art/icon-${icon}.svg`} alt="" />
                  <span className="quick-card__body">
                    <span className="quick-card__name">{instance.name}</span>
                    <span className="quick-card__meta">
                      {instance.loader_type ? LOADER_LABELS[instance.loader_type] : '—'} · {instance.minecraft_version ?? '—'}
                    </span>
                    <span className={`badge ${b.cls}`}>{b.text}</span>
                  </span>
                  <IconMore size={16} />
                </button>
              );
            })}
          </div>
        </>
      )}

      <div className="stat-cards">
        {stat(<IconGamepad size={24} />, formatDuration(stats?.total_play_seconds), 'Время в играх')}
        {stat(<IconCube size={24} />, mcInstances.length, 'Конфигураций', 'worlds')}
        {stat(<IconGlobe size={24} />, mcWorlds?.length ?? 0, `Миров · ${formatBytes(totalWorldBytes)}`, 'worlds')}
        {stat(<IconDatabase size={24} />, usage ? formatBytes(usage.total_bytes) : '—', 'Данные на диске', 'settings')}
        {stat(<IconRocket size={24} />, runningCount, 'Запущено сейчас')}
      </div>

      {recentWorlds.length > 0 && (
        <>
          <div className="section-title">
            <h2>Последние миры</h2>
          </div>
          <div className="quick-grid">
            {recentWorlds.map((w) => (
              <button key={`${w.instance_id}/${w.world}`} type="button" className="quick-card" onClick={() => onNavigate('worlds')}>
                <span className="quick-card__name">{w.display_name}</span>
                <span className="quick-card__meta">
                  {w.profile_name} · {formatBytes(w.size.total_bytes)}
                </span>
                <span className="quick-card__meta">
                  {w.last_saved_at ? `Сохранён ${new Date(w.last_saved_at).toLocaleDateString('ru-RU')}` : '—'}
                </span>
              </button>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
