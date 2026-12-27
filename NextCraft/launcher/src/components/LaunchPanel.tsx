import { useEffect, useRef, useState } from 'react';
import * as api from '../api';
import { toastOk } from './Toast';
import type { AuthStatus, GameDiagnostics, GameStatus, Instance } from '../types';

interface Props {
  instance: Instance;
}

export default function LaunchPanel({ instance }: Props) {
  const [auth, setAuth] = useState<AuthStatus | null>(null);
  const [authError, setAuthError] = useState<string | null>(null);
  const [authBusy, setAuthBusy] = useState(false);

  const [game, setGame] = useState<GameStatus | null>(null);
  const [launchError, setLaunchError] = useState<string | null>(null);
  const [launchBusy, setLaunchBusy] = useState(false);
  const [logMessage, setLogMessage] = useState<string | null>(null);
  const [diag, setDiag] = useState<GameDiagnostics | null>(null);
  const [showLogTail, setShowLogTail] = useState(false);
  const pollRef = useRef<number | null>(null);

  const installed = instance.status === 'installed';
  const signedIn = auth?.phase === 'signed_in' && auth.profile !== null;
  const awaiting = auth?.phase === 'awaiting';
  const running = game?.running === true;

  const refreshAuth = () => {
    api
      .authStatus()
      .then(setAuth)
      .catch((error) => setAuthError(String(error)));
  };

  useEffect(() => {
    refreshAuth();
    api
      .gameStatus(instance.id)
      .then((status) => {
        if (status) setGame(status);
      })
      .catch(() => {});
    setDiag(null);
    setShowLogTail(false);
  }, [instance.id]);

  // Load crash diagnostics once the game has exited.
  useEffect(() => {
    if (game?.state !== 'exited') {
      setDiag(null);
      return;
    }
    api
      .gameDiagnostics(instance.id)
      .then(setDiag)
      .catch(() => {});
  }, [game?.state, instance.id]);

  // Poll auth while a device-code login is pending, and game status while
  // the game process is tracked as running.
  useEffect(() => {
    if (!awaiting && !running) return;
    pollRef.current = window.setInterval(() => {
      if (awaiting) refreshAuth();
      if (running) {
        api
          .gameStatus(instance.id)
          .then((status) => {
            if (status) setGame(status);
          })
          .catch(() => {});
      }
    }, 1500);
    return () => {
      if (pollRef.current !== null) window.clearInterval(pollRef.current);
    };
  }, [awaiting, running, instance.id]);

  const handleLogin = () => {
    setAuthError(null);
    setAuthBusy(true);
    api
      .beginMicrosoftLogin()
      .then(() => refreshAuth())
      .catch((error) => setAuthError(String(error)))
      .finally(() => setAuthBusy(false));
  };

  const handleCancelLogin = () => {
    api.cancelMicrosoftLogin().catch(() => {});
    refreshAuth();
  };

  const handleLogout = () => {
    setAuthError(null);
    api
      .microsoftLogout()
      .then(refreshAuth)
      .catch((error) => setAuthError(String(error)));
  };

  const handleOpenPage = () => {
    api.openLoginPage().catch((error) => setAuthError(String(error)));
  };

  const handlePlay = () => {
    setLaunchError(null);
    setLaunchBusy(true);
    api
      .launchGame(instance.id)
      .then((info) => {
        try {
          localStorage.setItem(
            'nc:last_launch',
            JSON.stringify({ instanceId: instance.id, name: instance.name, at: Date.now() }),
          );
        } catch {
          /* ignore */
        }
        toastOk(
          info?.offline
            ? `Запущено (offline): ${instance.name}`
            : `Запущено: ${instance.name}`,
        );
      })
      .then(() => api.gameStatus(instance.id))
      .then((status) => {
        if (status) setGame(status);
      })
      .catch((error) => setLaunchError(String(error)))
      .finally(() => setLaunchBusy(false));
  };

  const handleStop = () => {
    api.stopGame(instance.id).catch((error) => setLaunchError(String(error)));
  };

  const handleOpenLog = () => {
    setLogMessage(null);
    api
      .openGameLog(instance.id)
      .then(() => setLogMessage('Лог открыт.'))
      .catch((error) => setLogMessage(String(error)));
  };

  const handleOpenFolder = () => {
    setLogMessage(null);
    api
      .openInstanceFolder(instance.id)
      .then(() => setLogMessage('Папка игры открыта.'))
      .catch((error) => setLogMessage(String(error)));
  };

  const handleOpenCrash = () => {
    setLogMessage(null);
    api
      .openCrashReport(instance.id)
      .then(() => setLogMessage('Отчёт об ошибке открыт.'))
      .catch((error) => setLogMessage(String(error)));
  };

  return (
    <section className="install-section">
      <h3>Аккаунт Minecraft</h3>
      {authError && <p className="notice notice--error">{authError}</p>}
      {auth === null && <p className="muted">Загрузка статуса…</p>}

      {auth?.phase === 'signed_out' && (
        <div className="install-actions">
          <span className="badge badge--status">Гостевой режим</span>
          <span className="muted">
            NextCraft Engine и все функции лаунчера работают без входа. Minecraft Original
            запускается в offline-режиме (локальное имя, синглплеер); вход через Microsoft
            нужен только для официальных онлайн-функций.
          </span>
          <button
            type="button"
            className="button button--ghost"
            onClick={handleLogin}
            disabled={authBusy}
          >
            {authBusy ? 'Запуск входа…' : 'Войти через Microsoft (для Minecraft)'}
          </button>
          {auth.has_stored_session && (
            <span className="muted">Найдена сохранённая сессия — вход будет восстановлен автоматически.</span>
          )}
        </div>
      )}

      {awaiting && auth?.prompt && (
        <div className="device-login">
          <p>
            Откройте страницу Microsoft и введите код:{' '}
            <span className="device-login__code mono">{auth.prompt.user_code}</span>
          </p>
          <p className="muted">
            Страница:{' '}
            <span className="mono">{auth.prompt.verification_uri}</span>
          </p>
          <div className="install-actions">
            <button type="button" className="button button--primary" onClick={handleOpenPage}>
              Открыть страницу Microsoft
            </button>
            <button type="button" className="button button--ghost" onClick={handleCancelLogin}>
              Отмена
            </button>
          </div>
          <p className="muted">Ожидание подтверждения в браузере…</p>
        </div>
      )}

      {auth?.phase === 'error' && (
        <div className="install-actions">
          <p className="notice notice--error">{auth.error ?? 'Ошибка авторизации'}</p>
          <button type="button" className="button button--primary" onClick={handleLogin} disabled={authBusy}>
            Войти через Microsoft
          </button>
        </div>
      )}

      {signedIn && auth?.profile && (
        <div className="install-actions">
          <span>
            Игрок: <strong>{auth.profile.name}</strong>{' '}
            <span className="mono muted">{auth.profile.uuid}</span>
          </span>
          <button type="button" className="button button--ghost" onClick={handleLogout}>
            Выйти
          </button>
        </div>
      )}

      {installed && (
        <>
          <h3 style={{ marginTop: '1.5rem' }}>Запуск игры</h3>
          {!signedIn && auth?.phase !== 'awaiting' && (
            <p className="muted">
              Offline-режим: Minecraft запустится без Microsoft-аккаунта под локальным
              именем — доступны одиночная игра и свои миры. Для Realms и онлайн-серверов
              с лицензией войдите через Microsoft.
            </p>
          )}
          {signedIn && !running && game?.state === 'exited' && (
            <div className="notice">
              <p>
                Игра завершена
                {game.exit_code !== null ? ` (код ${game.exit_code})` : ''}.
                {diag?.latest_crash_report && ' Обнаружен crash report.'}
              </p>
              {diag && diag.crash_reports.length > 0 && (
                <p className="muted">
                  Отчёты: {diag.crash_reports.slice(0, 3).join(', ')}
                </p>
              )}
              {diag && diag.log_tail.length > 0 && (
                <button
                  type="button"
                  className="button button--ghost"
                  onClick={() => setShowLogTail((value) => !value)}
                >
                  {showLogTail ? 'Скрыть лог' : 'Показать хвост лога'}
                </button>
              )}
              {showLogTail && diag && (
                <pre className="log-tail mono">{diag.log_tail.join('\n')}</pre>
              )}
            </div>
          )}
          {launchError && <p className="notice notice--error">{launchError}</p>}
          {logMessage && <p className="muted">{logMessage}</p>}
          <div className="install-actions">
            {running ? (
              <>
                <span className="badge badge--ok">Игра запущена</span>
                <span className="mono muted">PID {game?.pid}</span>
                <button type="button" className="button button--ghost" onClick={handleStop}>
                  Закрыть игру
                </button>
              </>
            ) : (
              <button
                type="button"
                className="button button--primary"
                onClick={handlePlay}
                disabled={launchBusy || auth?.phase === 'awaiting'}
              >
                {launchBusy ? 'Запуск…' : 'Играть'}
              </button>
            )}
            {(running || game?.state === 'exited') && (
              <button type="button" className="button button--ghost" onClick={handleOpenLog}>
                Открыть лог
              </button>
            )}
            {game?.state === 'exited' && (
              <>
                <button type="button" className="button button--ghost" onClick={handleOpenFolder}>
                  Папка игры
                </button>
                {diag?.latest_crash_report && (
                  <button type="button" className="button button--ghost" onClick={handleOpenCrash}>
                    Crash report
                  </button>
                )}
              </>
            )}
          </div>
        </>
      )}
    </section>
  );
}
