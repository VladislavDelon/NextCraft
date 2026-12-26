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
  IconHome,
  IconLayers,
  IconPulse,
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
      { id: 'profiles', label: 'Профили', icon: IconLayers },
      { id: 'vanilla', label: 'Vanilla', icon: IconCube },
      { id: 'modded', label: 'Modded', icon: IconGrid },
      { id: 'engine', label: 'NextCraft Engine', icon: IconEngine },
      { id: 'worlds', label: 'Мои миры', icon: IconGlobe },
      { id: 'stats', label: 'Статистика', icon: IconChart },
    ],
  },
  {
    label: 'Система',
    items: [
      { id: 'java', label: 'Java', icon: IconCoffee },
      { id: 'diagnostics', label: 'Диагностика', icon: IconPulse },
      { id: 'settings', label: 'Настройки', icon: IconGear },
    ],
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
                <span className={`badge ${accountIsGuest ? 'badge--status' : 'badge--ok'}`}>
                  {accountLabel}
                </span>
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
