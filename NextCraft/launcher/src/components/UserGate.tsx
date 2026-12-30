import { useEffect, useState } from 'react';
import Logo from './Logo';
import {
  createLocalUser,
  loginAsGuest,
  loginLocalUser,
  needsUserSetup,
} from '../api';
import type { UserInfo } from '../types';

interface Props {
  /** Called after a successful login/create/guest entry. */
  onAuthenticated: (user: UserInfo) => void;
}

type Mode = 'create' | 'login' | 'guest';

export default function UserGate({ onAuthenticated }: Props) {
  const [mode, setMode] = useState<Mode | null>(null);
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [password2, setPassword2] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [firstRun, setFirstRun] = useState<boolean | null>(null);

  useEffect(() => {
    needsUserSetup()
      .then((setup) => {
        setFirstRun(setup);
        setMode((m) => m ?? (setup ? 'create' : 'login'));
      })
      .catch(() => {
        setFirstRun(false);
        setMode((m) => m ?? 'login');
      });
  }, []);

  const effectiveMode: Mode = mode ?? 'login';

  const fail = (err: unknown) => setError(String(err));

  const submit = async () => {
    setError(null);
    const name = username.trim();
    if (!name) {
      setError('Введите имя пользователя.');
      return;
    }
    if (effectiveMode === 'create' && password.length < 8) {
      setError('Пароль должен быть не короче 8 символов.');
      return;
    }
    if (effectiveMode === 'login' && password.length < 6) {
      setError('Пароль должен быть не короче 6 символов.');
      return;
    }
    if (effectiveMode === 'create' && password !== password2) {
      setError('Пароли не совпадают.');
      return;
    }
    setBusy(true);
    try {
      const user =
        effectiveMode === 'create'
          ? await createLocalUser(name, password)
          : effectiveMode === 'login'
            ? await loginLocalUser(name, password)
            : await loginAsGuest();
      onAuthenticated(user);
    } catch (err) {
      fail(err);
    } finally {
      setBusy(false);
    }
  };

  const isFirst = firstRun === true;

  return (
    <div className="gate">
      <div className="gate__card">
        <div className="gate__brand">
          <Logo />
        </div>
        <p className="muted gate__subtitle">
          {isFirst
            ? 'Первый запуск — создайте учётную запись NextCraft. Пароли хранятся только в виде хешей.'
            : 'Войдите в свою учётную запись или продолжите как гость.'}
        </p>

        <div className="tabs gate__tabs" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={effectiveMode === 'login'}
            className={`tab ${effectiveMode === 'login' ? 'tab--active' : ''}`}
            onClick={() => {
              setMode('login');
              setError(null);
            }}
          >
            Вход
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={effectiveMode === 'create'}
            className={`tab ${effectiveMode === 'create' ? 'tab--active' : ''}`}
            onClick={() => {
              setMode('create');
              setError(null);
            }}
          >
            Регистрация
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={effectiveMode === 'guest'}
            className={`tab ${effectiveMode === 'guest' ? 'tab--active' : ''}`}
            onClick={() => {
              setMode('guest');
              setError(null);
            }}
          >
            Гость
          </button>
        </div>

        {effectiveMode !== 'guest' ? (
          <div className="gate__form">
            <div className="field">
              <label htmlFor="gate-user">Имя пользователя</label>
              <input
                id="gate-user"
                className="input"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                autoFocus
                autoComplete="username"
              />
            </div>
            <div className="field">
              <label htmlFor="gate-pass">Пароль</label>
              <input
                id="gate-pass"
                className="input"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete={effectiveMode === 'create' ? 'new-password' : 'current-password'}
                onKeyDown={(e) => e.key === 'Enter' && submit()}
              />
            </div>
            {effectiveMode === 'create' && (
              <div className="field">
                <label htmlFor="gate-pass2">Повторите пароль</label>
                <input
                  id="gate-pass2"
                  className="input"
                  type="password"
                  value={password2}
                  onChange={(e) => setPassword2(e.target.value)}
                  autoComplete="new-password"
                  onKeyDown={(e) => e.key === 'Enter' && submit()}
                />
              </div>
            )}
          </div>
        ) : (
          <p className="muted gate__subtitle">
            Гостевой режим — отдельное пространство данных без пароля. Позже можно
            создать полноценную учётную запись.
          </p>
        )}

        {effectiveMode !== 'guest' && (
          <p className="muted gate__subtitle">
            {effectiveMode === 'create'
              ? 'Аккаунт создаётся на сервере NextCraft. Без интернета он будет создан только на этом компьютере.'
              : 'Без интернета вход работает по паролю, сохранённому на этом компьютере.'}
          </p>
        )}

        {error && <p className="notice notice--error">{error}</p>}

        <div className="gate__actions">
          <button
            type="button"
            className="button button--primary button--lg"
            onClick={submit}
            disabled={busy}
          >
            {busy
              ? 'Подождите…'
              : effectiveMode === 'create'
                ? 'Создать аккаунт'
                : effectiveMode === 'login'
                  ? 'Войти'
                  : 'Продолжить гостем'}
          </button>
        </div>
      </div>
    </div>
  );
}
