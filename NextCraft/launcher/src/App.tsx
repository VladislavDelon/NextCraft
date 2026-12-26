import { useEffect, useState } from 'react';
import AppLayout from './layouts/AppLayout';
import HomePage from './pages/HomePage';
import InstancesPage from './pages/InstancesPage';
import ModdedPage from './pages/ModdedPage';
import NewInstancePage from './pages/NewInstancePage';
import ManageInstancePage from './pages/ManageInstancePage';
import SettingsPage from './pages/SettingsPage';
import JavaPage from './pages/JavaPage';
import DiagnosticsPage from './pages/DiagnosticsPage';
import EnginePage from './pages/EnginePage';
import WorldsPage from './pages/WorldsPage';
import StatsPage from './pages/StatsPage';
import { authStatus, getAppInfo, getDataDir, guestProfile } from './api';
import type { AppInfo, AuthStatus, DataDirInfo, GuestProfile, Instance, View } from './types';

export default function App() {
  const [view, setView] = useState<View>('home');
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
      {view === 'home' && <HomePage onNavigate={navigate} />}
      {view === 'profiles' && <InstancesPage onNavigate={navigate} preset="all" />}
      {view === 'vanilla' && <InstancesPage onNavigate={navigate} preset="vanilla" />}
      {view === 'modded' && <ModdedPage onNavigate={navigate} />}
      {view === 'engine' && <EnginePage />}
      {view === 'worlds' && <WorldsPage onNavigate={navigate} />}
      {view === 'stats' && <StatsPage />}
      {view === 'new' && <NewInstancePage onBack={() => navigate('profiles')} />}
      {view === 'manage' && (
        <ManageInstancePage
          instance={selected}
          onBack={() => navigate('profiles')}
          onOpenCatalog={() => navigate('modded')}
          onOpenEngine={() => navigate('engine')}
        />
      )}
      {view === 'java' && <JavaPage />}
      {view === 'diagnostics' && <DiagnosticsPage />}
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
