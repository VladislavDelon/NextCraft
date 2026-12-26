import { useEffect, useState } from 'react';
import AppLayout from './layouts/AppLayout';
import InstancesPage from './pages/InstancesPage';
import NewInstancePage from './pages/NewInstancePage';
import ManageInstancePage from './pages/ManageInstancePage';
import ModsPage from './pages/ModsPage';
import ModpacksPage from './pages/ModpacksPage';
import SettingsPage from './pages/SettingsPage';
import EnginePage from './pages/EnginePage';
import { authStatus, getAppInfo, getDataDir, guestProfile } from './api';
import type { AppInfo, AuthStatus, DataDirInfo, GuestProfile, Instance, View } from './types';

export default function App() {
  const [view, setView] = useState<View>('instances');
  const [selected, setSelected] = useState<Instance | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfo | undefined>();
  const [dataDir, setDataDir] = useState<DataDirInfo | null>(null);
  const [auth, setAuth] = useState<AuthStatus | null>(null);
  const [guest, setGuest] = useState<GuestProfile | null>(null);
  const [backendError, setBackendError] = useState<string | undefined>();

  const refreshAuth = () => {
    authStatus().then(setAuth).catch(() => setAuth(null));
    guestProfile().then(setGuest).catch(() => setGuest(null));
  };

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
    authStatus()
      .then((status) => {
        if (alive) setAuth(status);
      })
      .catch(() => {});
    guestProfile()
      .then((profile) => {
        if (alive) setGuest(profile);
      })
      .catch(() => {});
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

  const signedIn = auth?.phase === 'signed_in' && auth.profile !== null;

  return (
    <AppLayout
      active={view}
      onNavigate={navigate}
      appInfo={appInfo}
      backendError={backendError}
      accountLabel={signedIn ? `Microsoft: ${auth?.profile?.name ?? ''}` : `Гость: ${guest?.name ?? 'Player'}`}
      accountIsGuest={!signedIn}
    >
      {view === 'instances' && <InstancesPage onNavigate={navigate} />}
      {view === 'new' && <NewInstancePage onBack={() => navigate('instances')} />}
      {view === 'manage' && (
        <ManageInstancePage
          instance={selected}
          onBack={() => navigate('instances')}
          onOpenCatalog={() => navigate('mods')}
          onOpenEngine={() => navigate('engine')}
        />
      )}
      {view === 'mods' && <ModsPage />}
      {view === 'modpacks' && <ModpacksPage onInstanceCreated={() => navigate('instances')} />}
      {view === 'engine' && <EnginePage />}
      {view === 'settings' && (
        <SettingsPage
          dataDir={dataDir}
          onDataDirChanged={refreshDataDir}
          guest={guest}
          onGuestChanged={setGuest}
          auth={auth}
          onAuthChanged={refreshAuth}
        />
      )}
    </AppLayout>
  );
}
