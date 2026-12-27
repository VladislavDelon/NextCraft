import type { ReactNode } from 'react';
import Logo from '../components/Logo';
import {
  IconCube,
  IconGear,
  IconGlobe,
  IconHome,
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

const NAV: NavEntry[] = [
  { id: 'home', label: 'Главная', icon: IconHome },
  { id: 'games', label: 'Игры', icon: IconCube },
  { id: 'mods', label: 'Моды и сборки', icon: IconSpark },
  { id: 'worlds', label: 'Мои миры', icon: IconGlobe },
  { id: 'settings', label: 'Настройки', icon: IconGear },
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
          {NAV.map((item) => (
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
                  onClick={() => onNavigate('settings')}
                  title="Учётная запись (в настройках)"
                >
                  <IconUser size={14} />
                  {accountLabel}
                  {accountIsGuest ? ' (гость)' : ''}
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
