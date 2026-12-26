import { useState } from 'react';
import InstancesPage from './InstancesPage';
import ModsPage from './ModsPage';
import ModpacksPage from './ModpacksPage';
import type { Instance, View } from '../types';

interface Props {
  onNavigate: (view: View, instance?: Instance | null) => void;
}

const TABS = [
  { id: 'profiles', label: 'Профили' },
  { id: 'mods', label: 'Каталог модов' },
  { id: 'packs', label: 'Сборки' },
] as const;

type TabId = (typeof TABS)[number]['id'];

export default function ModdedPage({ onNavigate }: Props) {
  const [tab, setTab] = useState<TabId>('profiles');

  return (
    <div className="page page--wide">
      <header className="page-header">
        <div>
          <h1>Modded</h1>
          <p>Minecraft с Fabric и NeoForge — моды, сборки и зависимости.</p>
        </div>
        <div className="page-header__actions">
          <button type="button" className="button button--primary" onClick={() => onNavigate('new')}>
            Новый профиль
          </button>
        </div>
      </header>

      <div className="tabs" role="tablist">
        {TABS.map((t) => (
          <button
            key={t.id}
            type="button"
            role="tab"
            aria-selected={tab === t.id}
            className={`tab ${tab === t.id ? 'tab--active' : ''}`}
            onClick={() => setTab(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      <div className="tab-panel">
        {tab === 'profiles' && <InstancesPage onNavigate={onNavigate} preset="modded" bare />}
        {tab === 'mods' && <ModsPage bare />}
        {tab === 'packs' && (
          <ModpacksPage
            bare
            onInstanceCreated={() => onNavigate('profiles')}
          />
        )}
      </div>
    </div>
  );
}
