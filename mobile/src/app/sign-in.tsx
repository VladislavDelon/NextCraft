import { useState } from 'react';
import { Image, KeyboardAvoidingView, Platform, ScrollView, StyleSheet, Text, View } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';
import { router } from 'expo-router';

import { Button, Card, Input, Notice, Subtitle, Title } from '@/components/ui';
import { useSession } from '@/lib/session';
import { colors, spacing } from '@/lib/theme';

type Mode = 'login' | 'register';

export default function SignInScreen() {
  const { signIn } = useSession();
  const [mode, setMode] = useState<Mode>('login');
  const [loginName, setLoginName] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const submit = async () => {
    const normalizedLogin = loginName.trim();
    if (!/^[A-Za-z0-9_.-]{3,32}$/.test(normalizedLogin)) {
      setError('Логин: 3–32 символа, латиница, цифры, _ . -');
      return;
    }
    if (password.length < 8) {
      setError('Пароль должен быть не короче 8 символов.');
      return;
    }
    if (mode === 'register' && password !== confirmPassword) {
      setError('Пароли не совпадают.');
      return;
    }

    setLoading(true);
    setError(null);
    try {
      await signIn(mode, normalizedLogin, password);
      router.replace('/');
    } catch (submitError) {
      setError(submitError instanceof Error ? submitError.message : 'Не удалось выполнить вход.');
    } finally {
      setLoading(false);
    }
  };

  const switchMode = (nextMode: Mode) => {
    setMode(nextMode);
    setError(null);
    setConfirmPassword('');
  };

  return (
    <SafeAreaView style={styles.safe}>
      <KeyboardAvoidingView behavior={Platform.OS === 'ios' ? 'padding' : undefined} style={styles.flex}>
        <ScrollView contentContainerStyle={styles.content} keyboardShouldPersistTaps="handled">
          <View style={styles.hero}>
            <Image resizeMode="contain" source={require('../../assets/logo.png')} style={styles.logo} />
            <Title>NextCraft</Title>
            <Subtitle>Мобильный доступ к аккаунту, скину и настройкам лаунчера.</Subtitle>
          </View>

          <Card>
            <View style={styles.tabs}>
              <ModeButton active={mode === 'login'} label="Вход" onPress={() => switchMode('login')} />
              <ModeButton active={mode === 'register'} label="Регистрация" onPress={() => switchMode('register')} />
            </View>

            <Input label="Логин" onChangeText={setLoginName} placeholder="next_player" value={loginName} />
            <Input label="Пароль" onChangeText={setPassword} placeholder="Минимум 8 символов" secureTextEntry value={password} />
            {mode === 'register' ? (
              <Input label="Повторите пароль" onChangeText={setConfirmPassword} placeholder="Ещё раз" secureTextEntry value={confirmPassword} />
            ) : null}

            <Notice text={error} />
            <Button loading={loading} onPress={submit}>
              {mode === 'login' ? 'Войти' : 'Создать аккаунт'}
            </Button>
          </Card>
        </ScrollView>
      </KeyboardAvoidingView>
    </SafeAreaView>
  );
}

function ModeButton({ active, label, onPress }: { active: boolean; label: string; onPress: () => void }) {
  return (
    <Text onPress={onPress} style={[styles.modeButton, active && styles.modeButtonActive]}>
      {label}
    </Text>
  );
}

const styles = StyleSheet.create({
  safe: {
    backgroundColor: colors.background,
    flex: 1,
  },
  flex: {
    flex: 1,
  },
  content: {
    flexGrow: 1,
    gap: spacing.xl,
    justifyContent: 'center',
    padding: spacing.lg,
  },
  hero: {
    alignItems: 'center',
    gap: spacing.sm,
  },
  logo: {
    height: 82,
    width: 82,
  },
  tabs: {
    backgroundColor: colors.surfaceLight,
    borderRadius: 15,
    flexDirection: 'row',
    padding: 4,
  },
  modeButton: {
    borderRadius: 12,
    color: colors.muted,
    flex: 1,
    fontSize: 15,
    fontWeight: '800',
    overflow: 'hidden',
    paddingVertical: 11,
    textAlign: 'center',
  },
  modeButtonActive: {
    backgroundColor: colors.accent,
    color: '#071009',
  },
});
