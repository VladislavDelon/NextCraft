import type { ReactNode } from 'react';
import Logo from '../components/Logo';
import type { AppInfo, View } from '../types';

interface Props {
  active: View;
  onNavigate: (view: View) => void;
  appInfo?: AppInfo;
  backendError?: string;
  children: ReactNode;
}

const NAV: { id: View; label: string }[] = [
  { id: 'instances', label: 'Мои сборки' },
  { id: 'mods', label: 'Моды' },
  { id: 'modpacks', label: 'Сборки' },
  { id: 'new', label: 'Новая сборка' },
  { id: 'settings', label: 'Настройки' },
];

export default function AppLayout({ active, onNavigate, appInfo, backendError, children }: Props) {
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
              {item.label}
            </button>
          ))}
        </nav>
        <div className="sidebar__footer">
          {appInfo ? (
            <div className="sidebar__meta">
              <span>{appInfo.name}</span>
              <span className="muted">
                v{appInfo.appVersion} · {appInfo.os}
              </span>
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
    </div>
  );
}
