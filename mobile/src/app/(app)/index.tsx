import { useCallback, useEffect, useState } from 'react';
import { RefreshControl, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';

import { Button, Card, Input, Notice, Subtitle, Title } from '@/components/ui';
import { ApiError, getRelease, type ReleaseInfo, type SkinModel } from '@/lib/api';
import { useSession } from '@/lib/session';
import { colors, spacing } from '@/lib/theme';

export default function AccountScreen() {
  const { user, refreshProfile, updateSkinModel, signOut, changePassword, forgetLocalSession } = useSession();
  const [release, setRelease] = useState<ReleaseInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [skinLoading, setSkinLoading] = useState<SkinModel | null>(null);
  const [password, setPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [passwordLoading, setPasswordLoading] = useState(false);

  const handleError = useCallback(
    (screenError: unknown) => {
      if (screenError instanceof ApiError && screenError.status === 401) {
        forgetLocalSession();
        return;
      }
      setError(screenError instanceof Error ? screenError.message : 'Не удалось загрузить аккаунт.');
    },
    [forgetLocalSession],
  );

  const load = useCallback(async () => {
    try {
      await refreshProfile();
    } catch (loadError) {
      handleError(loadError);
    }
  }, [handleError, refreshProfile]);

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- the initial profile load updates state after the network request finishes.
    void load();
    getRelease()
      .then(setRelease)
      .catch(() => setRelease(null));
  }, [load]);

  const reload = async () => {
    setError(null);
    setRefreshing(true);
    await load();
    setRefreshing(false);
  };

  const selectSkin = async (model: SkinModel) => {
    if (model === user?.skinModel) return;
    setSkinLoading(model);
    setError(null);
    setNotice(null);
    try {
      await updateSkinModel(model);
      setNotice('Форма скина сохранена.');
    } catch (skinError) {
      handleError(skinError);
    } finally {
      setSkinLoading(null);
    }
  };

  const submitPasswordChange = async () => {
    if (newPassword.length < 8) {
      setError('Новый пароль должен быть не короче 8 символов.');
      return;
    }
    if (newPassword !== confirmPassword) {
      setError('Новые пароли не совпадают.');
      return;
    }

    setPasswordLoading(true);
    setError(null);
    setNotice(null);
    try {
      await changePassword(password, newPassword);
    } catch (passwordError) {
      setPasswordLoading(false);
      setError(passwordError instanceof Error ? passwordError.message : 'Не удалось изменить пароль.');
    }
  };

  const skinModel = user?.skinModel ?? 'steve';

  return (
    <SafeAreaView edges={['bottom']} style={styles.safe}>
      <ScrollView
        contentContainerStyle={styles.content}
        refreshControl={<RefreshControl colors={[colors.accent]} onRefresh={reload} refreshing={refreshing} tintColor={colors.accent} />}>
        <View style={styles.header}>
          <View style={styles.avatar}>
            <Text style={styles.avatarText}>{(user?.login ?? 'N').slice(0, 1).toUpperCase()}</Text>
          </View>
          <View style={styles.headerText}>
            <Title style={styles.login}>{user?.login ?? 'Загрузка…'}</Title>
            <Subtitle>Аккаунт NextCraft</Subtitle>
          </View>
        </View>

        <Notice text={error} />
        <Notice kind="ok" text={notice} />

        <Card>
          <Text style={styles.sectionTitle}>Скин</Text>
          <Text style={styles.sectionText}>Выбери форму рук для своего скина. Настройка синхронизируется с лаунчером.</Text>
          <View style={styles.skinRow}>
            <SkinButton active={skinModel === 'steve'} loading={skinLoading === 'steve'} model="steve" onPress={() => void selectSkin('steve')} />
            <SkinButton active={skinModel === 'alex'} loading={skinLoading === 'alex'} model="alex" onPress={() => void selectSkin('alex')} />
          </View>
        </Card>

        <Card>
          <Text style={styles.sectionTitle}>Безопасность</Text>
          <Input label="Текущий пароль" onChangeText={setPassword} secureTextEntry value={password} />
          <Input label="Новый пароль" onChangeText={setNewPassword} secureTextEntry value={newPassword} />
          <Input label="Повторите новый пароль" onChangeText={setConfirmPassword} secureTextEntry value={confirmPassword} />
          <Button disabled={!password || !newPassword || !confirmPassword} loading={passwordLoading} onPress={submitPasswordChange} variant="secondary">
            Изменить пароль
          </Button>
          <Text style={styles.hint}>После смены пароля все устройства выйдут из аккаунта, включая этот телефон.</Text>
        </Card>

        <Card>
          <Text style={styles.sectionTitle}>Лаунчер</Text>
          <View style={styles.releaseRow}>
            <Text style={styles.sectionText}>Последняя версия</Text>
            <Text style={styles.releaseVersion}>{release ? release.version : '—'}</Text>
          </View>
          <Text style={styles.hint}>Для скачивания лаунчера используй раздел Releases на GitHub или сайт NextCraft.</Text>
        </Card>

        <Button onPress={() => void signOut()} variant="danger">
          Выйти из аккаунта
        </Button>
      </ScrollView>
    </SafeAreaView>
  );
}

function SkinButton({ active, loading, model, onPress }: { active: boolean; loading: boolean; model: SkinModel; onPress: () => void }) {
  return (
    <View style={[styles.skinButton, active && styles.skinButtonActive]}>
      <Text style={styles.skinIcon}>{model === 'steve' ? '▣' : '▢'}</Text>
      <Text style={[styles.skinName, active && styles.skinNameActive]}>{model === 'steve' ? 'Стив' : 'Алекс'}</Text>
      <Text style={styles.skinDescription}>{model === 'steve' ? 'Широкие руки' : 'Узкие руки'}</Text>
      <Button loading={loading} onPress={onPress} variant={active ? 'primary' : 'secondary'}>
        {active ? 'Выбрано' : 'Выбрать'}
      </Button>
    </View>
  );
}

const styles = StyleSheet.create({
  safe: {
    backgroundColor: colors.background,
    flex: 1,
  },
  content: {
    gap: spacing.md,
    padding: spacing.lg,
    paddingBottom: spacing.xl,
  },
  header: {
    alignItems: 'center',
    flexDirection: 'row',
    gap: spacing.md,
  },
  avatar: {
    alignItems: 'center',
    backgroundColor: colors.accent,
    borderRadius: 27,
    height: 54,
    justifyContent: 'center',
    width: 54,
  },
  avatarText: {
    color: '#071009',
    fontSize: 24,
    fontWeight: '900',
  },
  headerText: {
    flex: 1,
    gap: 2,
  },
  login: {
    fontSize: 26,
  },
  sectionTitle: {
    color: colors.text,
    fontSize: 19,
    fontWeight: '800',
  },
  sectionText: {
    color: colors.muted,
    fontSize: 14,
    lineHeight: 20,
  },
  skinRow: {
    flexDirection: 'row',
    gap: spacing.md,
  },
  skinButton: {
    backgroundColor: colors.surfaceLight,
    borderColor: colors.border,
    borderRadius: 18,
    borderWidth: 1,
    flex: 1,
    gap: spacing.sm,
    padding: spacing.md,
  },
  skinButtonActive: {
    borderColor: colors.accent,
  },
  skinIcon: {
    color: colors.accent,
    fontSize: 34,
    fontWeight: '900',
    textAlign: 'center',
  },
  skinName: {
    color: colors.text,
    fontSize: 17,
    fontWeight: '800',
    textAlign: 'center',
  },
  skinNameActive: {
    color: colors.accent,
  },
  skinDescription: {
    color: colors.muted,
    fontSize: 12,
    textAlign: 'center',
  },
  hint: {
    color: colors.muted,
    fontSize: 12,
    lineHeight: 18,
  },
  releaseRow: {
    alignItems: 'center',
    flexDirection: 'row',
    justifyContent: 'space-between',
  },
  releaseVersion: {
    color: colors.accent,
    fontSize: 18,
    fontWeight: '900',
  },
});
