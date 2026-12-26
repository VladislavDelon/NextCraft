import type { ReactNode } from 'react';
import Logo from '../components/Logo';
import {
  IconChart,
  IconCoffee,
  IconCube,
  IconEngine,
  IconGear,
  IconGlobe,
  IconGrid,
  IconGauge,
  IconHome,
  IconLayers,
  IconPackage,
  IconPulse,
  IconSpark,
  IconUser,
} from '../components/Icons';
import { ToastHost } from '../components/Toast';
import type { AppInfo, View } from '../types';

interface Props {
  active: View;
  onNavigate: (view: View) => void;
  appInfo?: AppInfo;
  backendError?: string;
  accountLabel?: string;
  accountIsGuest?: boolean;
  children: ReactNode;
}

interface NavEntry {
  id: View;
  label: string;
  icon: (p: { size?: number }) => ReactNode;
}

interface NavGroup {
  label?: string;
  items: NavEntry[];
}

const NAV: NavGroup[] = [
  {
    items: [{ id: 'home', label: 'Главная', icon: IconHome }],
  },
  {
    label: 'Игры',
    items: [
      { id: 'profiles', label: 'Игровые конфигурации', icon: IconLayers },
      { id: 'vanilla', label: 'Vanilla', icon: IconCube },
      { id: 'modded', label: 'Modded', icon: IconGrid },
      { id: 'catalog', label: 'Каталог модов', icon: IconSpark },
      { id: 'packs', label: 'Модпаки', icon: IconPackage },
      { id: 'engine', label: 'NextCraft Engine', icon: IconEngine },
      { id: 'worlds', label: 'Библиотека миров', icon: IconGlobe },
      { id: 'stats', label: 'Статистика', icon: IconChart },
    ],
  },
  {
    label: 'Система',
    items: [
      { id: 'diagnostics', label: 'Диагностика', icon: IconPulse },
      { id: 'java', label: 'Java', icon: IconCoffee },
      { id: 'perf', label: 'Производительность', icon: IconGauge },
      { id: 'settings', label: 'Настройки', icon: IconGear },
    ],
  },
  {
    label: 'Пользователь',
    items: [{ id: 'users', label: 'Учётная запись', icon: IconUser }],
  },
];

export default function AppLayout({
  active,
  onNavigate,
  appInfo,
  backendError,
  accountLabel,
  accountIsGuest,
  children,
}: Props) {
  return (
    <div className="app">
      <aside className="sidebar">
        <div className="sidebar__brand">
          <Logo />
        </div>
        <nav className="sidebar__nav">
          {NAV.map((group, gi) => (
            <div key={gi} className="nav__group-wrap">
              {group.label && <div className="nav__group">{group.label}</div>}
              {group.items.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={`nav__item ${active === item.id ? 'nav__item--active' : ''}`}
                  onClick={() => onNavigate(item.id)}
                >
                  {item.icon({})}
                  {item.label}
                </button>
              ))}
            </div>
          ))}
        </nav>
        <div className="sidebar__footer">
          {appInfo ? (
            <div className="sidebar__meta">
              <span style={{ fontWeight: 700, letterSpacing: '0.08em', fontSize: '0.78rem' }}>
                NEXTCRAFT
              </span>
              <span className="muted">v{appInfo.appVersion}</span>
              {accountLabel && (
                <button
                  type="button"
                  className={`sidebar__user ${accountIsGuest ? 'sidebar__user--guest' : ''}`}
                  onClick={() => onNavigate('users')}
                  title="Учётная запись"
                >
                  {accountLabel}
                  {accountIsGuest ? ' · гость' : ''}
                </button>
              )}
            </div>
          ) : (
            <div className="sidebar__meta muted">Загрузка…</div>
          )}
        </div>
      </aside>
      <main className="main">
        {backendError && <div className="backend-error">Backend: {backendError}</div>}
        {children}
      </main>
      <ToastHost />
    </div>
  );
}
