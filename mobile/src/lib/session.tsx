import { createContext, useCallback, useContext, useMemo, useState, type PropsWithChildren } from 'react';

import {
  changePassword as changePasswordRequest,
  getProfile,
  login as loginRequest,
  logout as logoutRequest,
  register as registerRequest,
  setSkinModel as setSkinModelRequest,
  type Account,
  type SkinModel,
} from '@/lib/api';
import { useStorageState } from '@/lib/useStorageState';

type AuthMode = 'login' | 'register';

type SessionContextValue = {
  session: string | null;
  user: Account | null;
  isLoading: boolean;
  signIn: (mode: AuthMode, loginName: string, password: string) => Promise<void>;
  signOut: () => Promise<void>;
  forgetLocalSession: () => void;
  refreshProfile: () => Promise<void>;
  updateSkinModel: (model: SkinModel) => Promise<void>;
  changePassword: (password: string, newPassword: string) => Promise<void>;
};

const SessionContext = createContext<SessionContextValue | null>(null);

export function useSession() {
  const value = useContext(SessionContext);
  if (!value) throw new Error('useSession must be wrapped in a <SessionProvider />');
  return value;
}

export function SessionProvider({ children }: PropsWithChildren) {
  const [[isLoading, session], setSession] = useStorageState('nextcraft.session');
  const [user, setUser] = useState<Account | null>(null);

  const forgetLocalSession = useCallback(() => {
    setUser(null);
    setSession(null);
  }, [setSession]);

  const signIn = useCallback(
    async (mode: AuthMode, loginName: string, password: string) => {
      const request = mode === 'register' ? registerRequest : loginRequest;
      const auth = await request(loginName.trim(), password);
      setUser({ login: auth.login, skinModel: auth.skinModel });
      setSession(auth.token);
    },
    [setSession],
  );

  const signOut = useCallback(async () => {
    const token = session;
    forgetLocalSession();
    if (token) {
      try {
        await logoutRequest(token);
      } catch {
        // The local session is already gone; server-side revocation is best effort here.
      }
    }
  }, [forgetLocalSession, session]);

  const refreshProfile = useCallback(async () => {
    if (!session) return;
    const profile = await getProfile(session);
    setUser(profile);
  }, [session]);

  const updateSkinModel = useCallback(
    async (model: SkinModel) => {
      if (!session) throw new Error('Сессия недействительна.');
      const result = await setSkinModelRequest(session, model);
      setUser((current) => (current ? { ...current, skinModel: result.skinModel } : current));
    },
    [session],
  );

  const changePassword = useCallback(
    async (password: string, newPassword: string) => {
      if (!user) throw new Error('Сессия недействительна.');
      await changePasswordRequest(user.login, password, newPassword);
      forgetLocalSession();
    },
    [forgetLocalSession, user],
  );

  const value = useMemo(
    () => ({
      session,
      user,
      isLoading,
      signIn,
      signOut,
      forgetLocalSession,
      refreshProfile,
      updateSkinModel,
      changePassword,
    }),
    [session, user, isLoading, signIn, signOut, forgetLocalSession, refreshProfile, updateSkinModel, changePassword],
  );

  return <SessionContext.Provider value={value}>{children}</SessionContext.Provider>;
}
