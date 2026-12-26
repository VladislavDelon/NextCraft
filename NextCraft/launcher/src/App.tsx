import { useEffect, useState } from 'react';
import AppLayout from './layouts/AppLayout';
import UserGate from './components/UserGate';
import Logo from './components/Logo';
import HomePage from './pages/HomePage';
import InstancesPage from './pages/InstancesPage';
import ModsPage from './pages/ModsPage';
import ModpacksPage from './pages/ModpacksPage';
import NewInstancePage from './pages/NewInstancePage';
import ManageInstancePage from './pages/ManageInstancePage';
import SettingsPage from './pages/SettingsPage';
import JavaPage from './pages/JavaPage';
import DiagnosticsPage from './pages/DiagnosticsPage';
import PerformancePage from './pages/PerformancePage';
import EnginePage from './pages/EnginePage';
import WorldsPage from './pages/WorldsPage';
import StatsPage from './pages/StatsPage';
import UsersPage from './pages/UsersPage';
import {
  authStatus,
  currentLocalUser,
  getAppInfo,
  getDataDir,
  guestProfile,
} from './api';
import type {
  AppInfo,
  AuthStatus,
  DataDirInfo,
  GuestProfile,
  Instance,
  UserInfo,
  View,
} from './types';

export default function App() {
  const [view, setView] = useState<View>('home');
  const [selected, setSelected] = useState<Instance | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfo | undefined>();
  const [dataDir, setDataDir] = useState<DataDirInfo | null>(null);
  const [auth, setAuth] = useState<AuthStatus | null>(null);
  const [guest, setGuest] = useState<GuestProfile | null>(null);
  const [backendError, setBackendError] = useState<string | undefined>();
  const [localUser, setLocalUser] = useState<UserInfo | null>(null);
  const [gateReady, setGateReady] = useState(false);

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
    currentLocalUser()
      .then((user) => {
        if (alive) setLocalUser(user);
      })
      .catch(() => {})
      .finally(() => {
        if (alive) setGateReady(true);
      });
    return () => {
      alive = false;
    };
  }, []);

  // Microsoft/game auth is orthogonal to local NextCraft accounts.
  useEffect(() => {
    if (!localUser) return;
    refreshAuth();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [localUser?.id]);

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

  if (!gateReady) {
    return (
      <div className="gate gate--splash">
        <div className="gate__brand">
          <Logo />
        </div>
        <p className="muted">Загрузка…</p>
      </div>
    );
  }

  if (!localUser) {
    return (
      <UserGate
        onAuthenticated={(user) => {
          setLocalUser(user);
          setView('home');
        }}
      />
    );
  }

  return (
    <AppLayout
      active={view}
      onNavigate={navigate}
      appInfo={appInfo}
      backendError={backendError}
      accountLabel={localUser.username}
      accountIsGuest={localUser.isGuest}
    >
      {/* Remount all pages when the active local user changes so every
          list/settings view reloads the new user's isolated data. */}
      <div key={localUser.id} className="user-scope">
        {view === 'home' && <HomePage onNavigate={navigate} />}
        {view === 'profiles' && <InstancesPage onNavigate={navigate} preset="all" />}
        {view === 'vanilla' && <InstancesPage onNavigate={navigate} preset="vanilla" />}
        {view === 'modded' && <InstancesPage onNavigate={navigate} preset="modded" />}
        {view === 'catalog' && <ModsPage onNavigate={navigate} />}
        {view === 'packs' && (
          <ModpacksPage
            onInstanceCreated={() => navigate('profiles')}
          />
        )}
        {view === 'engine' && <EnginePage />}
        {view === 'worlds' && <WorldsPage onNavigate={navigate} />}
        {view === 'stats' && <StatsPage />}
        {view === 'perf' && <PerformancePage />}
        {view === 'new' && <NewInstancePage onBack={() => navigate('profiles')} />}
        {view === 'manage' && (
          <ManageInstancePage
            instance={selected}
            onBack={() => navigate('profiles')}
            onOpenCatalog={() => navigate('catalog')}
            onOpenEngine={() => navigate('engine')}
          />
        )}
        {view === 'java' && <JavaPage />}
        {view === 'diagnostics' && <DiagnosticsPage />}
        {view === 'users' && (
          <UsersPage current={localUser} onUserChanged={setLocalUser} />
        )}
        {view === 'settings' && (
          <SettingsPage
            dataDir={dataDir}
            onDataDirChanged={refreshDataDir}
            guest={guest}
            onGuestChanged={setGuest}
            auth={auth}
            onAuthChanged={refreshAuth}
            onNavigate={(v) => navigate(v)}
          />
        )}
      </div>
    </AppLayout>
  );
}
