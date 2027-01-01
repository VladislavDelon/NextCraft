import { SplashScreen } from 'expo-router';

import { useSession } from '@/lib/session';

SplashScreen.preventAutoHideAsync().catch(() => undefined);

export function SplashScreenController() {
  const { isLoading } = useSession();

  if (!isLoading) {
    SplashScreen.hide();
  }

  return null;
}
