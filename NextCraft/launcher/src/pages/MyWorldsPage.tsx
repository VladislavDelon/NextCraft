import { useState } from 'react';
import GamesPage from './GamesPage';
import WorldsPage from './WorldsPage';
import ImportModal from '../components/ImportModal';
import { getActiveInstance, listInstances } from '../api';
import type { Instance, View } from '../types';

interface Props {
  onNavigate: (view: View, instance?: Instance | null) => void;
}

const TABS = [
  { id: 'builds', label: 'Сборки' },
  { id: 'worlds', label: 'Миры' },
];

export default function MyWorldsPage({ onNavigate }: Props) {
  const [tab, setTab] = useState(() => sessionStorage.getItem('nextcraft.myTab') ?? 'builds');
  const [importing, setImporting] = useState<{ instances: Instance[]; activeId: string | null } | null>(null);
  // Changing the key reloads the list below after an import.
  const [reload, setReload] = useState(0);
  const choose = (id: string) => {
    sessionStorage.setItem('nextcraft.myTab', id);
    setTab(id);
  };

  const openImport = async () => {
    const [instances, active] = await Promise.all([listInstances(), getActiveInstance().catch(() => null)]);
    setImporting({ instances, activeId: active?.id ?? null });
  };

  return (
    <div className="page page--wide my-worlds">
      <header className="page-header page-header--worlds">
        <div>
          <h1>Мои миры</h1>
          <p className="muted">Ваши сборки Minecraft и сохранённые миры.</p>
        </div>
      </header>
      <div className="chips chips--spread">
        {TABS.map((t) => (
          <button key={t.id} type="button" className={`button ${tab === t.id ? 'button--success' : 'button--ghost'}`} onClick={() => choose(t.id)}>
            {t.label}
          </button>
        ))}
        <button type="button" className="button button--ghost chips__end" onClick={openImport}>
          Импортировать
        </button>
      </div>
      <div className="my-worlds__body" key={reload}>
        {tab === 'builds' ? <GamesPage onNavigate={onNavigate} /> : <WorldsPage onNavigate={onNavigate} />}
      </div>
      {importing && (
        <ImportModal
          instances={importing.instances}
          activeId={importing.activeId}
          onClose={() => setImporting(null)}
          onImported={() => setReload((n) => n + 1)}
        />
      )}
    </div>
  );
}
