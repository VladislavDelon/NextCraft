import { useLayoutEffect, useRef, type ReactNode } from 'react';
import Logo from '../components/Logo';
import {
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
];

/** Shrink-to-fit account name: long nicknames stay on one line. */
function FitName({ text }: { text: string }) {
  const ref = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const fit = () => {
      el.style.fontSize = '';
      let size = parseFloat(getComputedStyle(el).fontSize) || 14;
      while (el.scrollWidth > el.clientWidth && size > 8) {
        size -= 0.5;
        el.style.fontSize = `${size}px`;
      }
    };
    fit();
    const timer = window.setTimeout(fit, 300); // re-fit once webfonts settle
    return () => window.clearTimeout(timer);
  }, [text]);
  return <strong ref={ref}>{text}</strong>;
}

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
            <FitName text={accountLabel ?? ''} />
            {accountIsGuest && <span className="muted">гость</span>}
          </span>
        </button>
        {appInfo && <div className="sidebar__version">NextCraft v{appInfo.appVersion}</div>}
      </aside>
      <main className="main">
        {backendError && <div className="backend-error">Backend: {backendError}</div>}
        {children}
      </main>
      <ToastHost />
    </div>
  );
}
