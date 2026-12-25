import { useEffect, useState } from 'react';
import AppLayout from './layouts/AppLayout';
import InstancesPage from './pages/InstancesPage';
import NewInstancePage from './pages/NewInstancePage';
import ManageInstancePage from './pages/ManageInstancePage';
import ModsPage from './pages/ModsPage';
import ModpacksPage from './pages/ModpacksPage';
import SettingsPage from './pages/SettingsPage';
import { getAppInfo, getDataDir } from './api';
import type { AppInfo, DataDirInfo, Instance, View } from './types';

export default function App() {
  const [view, setView] = useState<View>('instances');
  const [selected, setSelected] = useState<Instance | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfo | undefined>();
  const [dataDir, setDataDir] = useState<DataDirInfo | null>(null);
  const [backendError, setBackendError] = useState<string | undefined>();

  useEffect(() => {
    let alive = true;
    getAppInfo()
      .then((info) => {
        if (alive) setAppInfo(info);
      })
      .catch((error) => {
        if (alive) setBackendError(String(error));
      });
    getDataDir()
      .then((info) => {
        if (alive) setDataDir(info);
      })
      .catch((error) => {
        if (alive) setBackendError(String(error));
      });
    return () => {
      alive = false;
    };
  }, []);

  const refreshDataDir = () => {
    getDataDir()
      .then(setDataDir)
      .catch((error) => setBackendError(String(error)));
  };

  const navigate = (next: View, instance?: Instance | null) => {
    setView(next);
    if (instance !== undefined) {
      setSelected(instance);
    }
  };

  return (
    <AppLayout active={view} onNavigate={navigate} appInfo={appInfo} backendError={backendError}>
      {view === 'instances' && <InstancesPage onNavigate={navigate} />}
      {view === 'new' && <NewInstancePage onBack={() => navigate('instances')} />}
      {view === 'manage' && <ManageInstancePage instance={selected} onBack={() => navigate('instances')} onOpenCatalog={() => navigate('mods')} />}
      {view === 'mods' && <ModsPage />}
      {view === 'modpacks' && <ModpacksPage onInstanceCreated={() => navigate('instances')} />}
      {view === 'settings' && <SettingsPage dataDir={dataDir} onDataDirChanged={refreshDataDir} />}
    </AppLayout>
  );
}
