import type { ReactNode } from 'react';
import Logo from '../components/Logo';
import {
  IconEngine,
  IconImage,
  IconPuzzle,
  IconServer,
  IconSun,
  IconGear,
  IconGlobe,
  IconHome,
} from '../components/Icons';
import SkinHead from '../components/SkinView';
import { ToastHost } from '../components/Toast';
import type { AppInfo, View } from '../types';

interface Props {
  active: View;
  onNavigate: (view: View) => void;
  appInfo?: AppInfo;
  backendError?: string;
  accountLabel?: string;
  accountIsGuest?: boolean;
  accountId: string;
  children: ReactNode;
}

interface NavEntry {
  id: View;
  label: string;
  icon: (p: { size?: number }) => ReactNode;
}

const NAV: NavEntry[] = [
  { id: 'home', label: 'Главная', icon: IconHome },
  { id: 'servers', label: 'Серверы', icon: IconServer },
  { id: 'mods', label: 'Моды и сборки', icon: IconPuzzle },
  { id: 'worlds', label: 'Мои миры', icon: IconGlobe },
  { id: 'resourcepacks', label: 'Ресурспаки', icon: IconImage },
  { id: 'shaders', label: 'Шейдеры', icon: IconSun },
  { id: 'settings', label: 'Настройки', icon: IconGear },
  { id: 'engine', label: 'NextCraft Engine', icon: IconEngine },
];

export default function AppLayout({
  active,
  onNavigate,
  appInfo,
  backendError,
  accountLabel,
  accountIsGuest,
  accountId,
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
        <button
          type="button"
          className={`sidebar__footer account-chip ${active === 'account' ? 'account-chip--active' : ''}`}
          onClick={() => onNavigate('account')}
          title={`Аккаунт${appInfo ? ` · NextCraft v${appInfo.appVersion}` : ''}`}
        >
          <SkinHead userId={accountId} />
          <span className="account-chip__text">
            <strong>NEXTCRAFT</strong>
            <span className="muted">
              {accountLabel}
              {accountIsGuest ? ' (гость)' : ''}
            </span>
          </span>
          <IconGear size={15} />
        </button>
      </aside>
      <main className="main">
        {backendError && <div className="backend-error">Backend: {backendError}</div>}
        {children}
      </main>
      <ToastHost />
    </div>
  );
}
