import { lazy, Suspense, useEffect, useState } from 'react';
import AppLayout from './layouts/AppLayout';
import UserGate from './components/UserGate';
import Logo from './components/Logo';
import UpdateBanner from './components/UpdateBanner';
import { adoptSkin, pullSkin, syncSkin } from './skin';
import {
  authStatus,
  currentLocalUser,
  getAppInfo,
  getDataDir,
  guestProfile,
  playerSkin,
  syncAccount,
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

// Lazy load pages for faster initial startup
const HomePage = lazy(() => import('./pages/HomePage'));
const ModsPage = lazy(() => import('./pages/ModsPage'));
const NewInstancePage = lazy(() => import('./pages/NewInstancePage'));
const ManageInstancePage = lazy(() => import('./pages/ManageInstancePage'));
const SettingsPage = lazy(() => import('./pages/SettingsPage'));
const MyWorldsPage = lazy(() => import('./pages/MyWorldsPage'));
const ServersPage = lazy(() => import('./pages/ServersPage'));
const AccountPage = lazy(() => import('./pages/AccountPage'));
const EnginePage = lazy(() => import('./pages/EnginePage'));
const ResourcePacksPage = lazy(() => import('./pages/ResourcePacksPage'));

// Loading fallback for lazy-loaded pages
function PageLoader() {
  return (
    <div className="page" style={{ display: 'flex', alignItems: 'center', justifyContent: 'center', minHeight: '400px' }}>
      <p className="muted">Загрузка…</p>
    </div>
  );
}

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
    // Critical: only fetch essential data on startup
    currentLocalUser()
      .then((user) => {
        if (alive) setLocalUser(user);
      })
      .catch(() => {})
      .finally(() => {
        if (alive) setGateReady(true);
      });

    // Defer non-critical data loading
    const deferredInit = setTimeout(() => {
      if (!alive) return;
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
    }, 100);

    return () => {
      alive = false;
      clearTimeout(deferredInit);
    };
  }, []);

  // Microsoft/game auth is orthogonal to local NextCraft accounts.
  useEffect(() => {
    if (!localUser) return;
    refreshAuth();
    syncSkin(localUser.id)
      .catch(() => {})
      .then(() => syncAccount())
      .catch(() => false)
      .then((skinUpdated) =>
        skinUpdated
          ? playerSkin().then((png) => {
              if (png?.length) adoptSkin(localUser.id, png);
            })
          : pullSkin(localUser.id),
      )
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [localUser?.id]);

  const refreshUser = () => {
    currentLocalUser()
      .then(setLocalUser)
      .catch((error) => setBackendError(String(error)));
  };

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
      accountId={localUser.id}
    >
      {/* Remount all pages when the active local user changes so every
          list/settings view reloads the new user's isolated data. */}
      <div key={localUser.id} className="user-scope">
        <Suspense fallback={<PageLoader />}>
          {view === 'home' && <HomePage onNavigate={navigate} />}
          {view === 'servers' && <ServersPage />}
          {view === 'mods' && <ModsPage />}
          {view === 'worlds' && <MyWorldsPage onNavigate={navigate} />}
          {view === 'settings' && (
            <SettingsPage dataDir={dataDir} onDataDirChanged={refreshDataDir} />
          )}
          {view === 'account' && (
            <AccountPage user={localUser} guest={guest} auth={auth} onGuestChanged={setGuest} onUserChanged={refreshUser} />
          )}
          {view === 'engine' && <EnginePage />}
          {view === 'resourcepacks' && <ResourcePacksPage key="rp" />}
          {view === 'shaders' && <ResourcePacksPage key="sh" kind="shaderpacks" />}
          {/* Modals */}
          {view === 'new' && <NewInstancePage onBack={() => navigate('worlds')} />}
          {view === 'manage' && (
            <ManageInstancePage
              instance={selected}
              onBack={() => navigate('worlds')}
              onOpenCatalog={() => navigate('mods')}
              onOpenEngine={() => navigate('engine')}
            />
          )}
        </Suspense>
      </div>
      <UpdateBanner />
    </AppLayout>
  );
}
