import { useCallback, useEffect, useState } from 'react';
import Modal from '../components/Modal';
import { toastError, toastOk } from '../components/Toast';
import {
  changeLocalPassword,
  createLocalUser,
  currentLocalUser,
  deleteLocalUser,
  listLocalUsers,
  logoutLocalUser,
  switchLocalUser,
} from '../api';
import type { UserInfo } from '../types';

interface Props {
  current: UserInfo | null;
  onUserChanged: (user: UserInfo | null) => void;
}

function formatDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '—';
  return d.toLocaleDateString('ru-RU', { day: '2-digit', month: '2-digit', year: 'numeric' });
}

export default function UsersPage({ current, onUserChanged }: Props) {
  const [users, setUsers] = useState<UserInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  // Create-user form
  const [showCreate, setShowCreate] = useState(false);
  const [newName, setNewName] = useState('');
  const [newPass, setNewPass] = useState('');
  const [newPass2, setNewPass2] = useState('');

  // Password change
  const [showPassword, setShowPassword] = useState(false);
  const [curPass, setCurPass] = useState('');
  const [newPassA, setNewPassA] = useState('');
  const [newPassB, setNewPassB] = useState('');

  // Delete confirmation
  const [deleteTarget, setDeleteTarget] = useState<UserInfo | null>(null);
  const [deleteConfirm, setDeleteConfirm] = useState('');

  const refresh = useCallback(() => {
    listLocalUsers()
      .then(setUsers)
      .catch((err) => {
        setError(String(err));
        setUsers([]);
      });
  }, []);

  useEffect(refresh, [refresh]);

  const act = async (id: string, fn: () => Promise<unknown>, okMsg?: string) => {
    setBusy(id);
    setError(null);
    try {
      await fn();
      if (okMsg) toastOk(okMsg);
      refresh();
      return true;
    } catch (err) {
      setError(String(err));
      toastError(String(err));
      return false;
    } finally {
      setBusy(null);
    }
  };

  const handleCreate = async () => {
    const name = newName.trim();
    if (!name) return setError('Введите имя пользователя.');
    if (newPass.length < 6) return setError('Пароль должен быть не короче 6 символов.');
    if (newPass !== newPass2) return setError('Пароли не совпадают.');
    const ok = await act('create', () => createLocalUser(name, newPass), `Пользователь «${name}» создан`);
    if (ok) {
      setShowCreate(false);
      setNewName('');
      setNewPass('');
      setNewPass2('');
      currentLocalUser().then(onUserChanged).catch(() => {});
    }
  };

  const handleSwitch = async (user: UserInfo) => {
    if (user.id === current?.id) return;
    const ok = await act(`switch-${user.id}`, () => switchLocalUser(user.id));
    if (ok) {
      const updated = await currentLocalUser().catch(() => null);
      onUserChanged(updated);
      toastOk(`Переключено на «${user.username}»`);
    }
  };

  const handleLogout = async () => {
    const ok = await act('logout', () => logoutLocalUser());
    if (ok) onUserChanged(null);
  };

  const handlePassword = async () => {
    if (!current) return;
    if (newPassA.length < 6) return setError('Новый пароль должен быть не короче 6 символов.');
    if (newPassA !== newPassB) return setError('Новые пароли не совпадают.');
    const ok = await act('password', () =>
      changeLocalPassword(current.id, curPass, newPassA),
    );
    if (ok) {
      setShowPassword(false);
      setCurPass('');
      setNewPassA('');
      setNewPassB('');
      toastOk('Пароль изменён');
    }
  };

  const handleDelete = async () => {
    if (!deleteTarget) return;
    const ok = await act(`delete-${deleteTarget.id}`, () =>
      deleteLocalUser(deleteTarget.id, deleteConfirm),
    );
    if (ok) {
      setDeleteTarget(null);
      setDeleteConfirm('');
      if (deleteTarget.id === current?.id) {
        onUserChanged(null);
      }
    }
  };

  return (
    <div className="page page--narrow">
      <header className="page-header">
        <div>
          <h1>Учётная запись</h1>
          <p className="muted">
            Локальные пользователи NextCraft. У каждого — свои конфигурации, миры,
            моды, статистика и резервные копии. Пароли хранятся только в виде хешей.
          </p>
        </div>
        <div className="page-header__actions">
          <button
            type="button"
            className="button button--ghost"
            onClick={handleLogout}
            disabled={busy === 'logout'}
          >
            Выйти
          </button>
        </div>
      </header>

      {error && <div className="notice notice--error">{error}</div>}

      {current && (
        <section className="section-card">
          <header className="section-card__header">
            <h3>Текущий пользователь</h3>
            <p>{current.isGuest ? 'Гостевой режим — без пароля' : 'Локальная учётная запись'}</p>
          </header>
          <div className="section-card__body settings-list">
            <div className="settings-row">
              <span>Имя</span>
              <span className="mono">{current.username}</span>
            </div>
            <div className="settings-row">
              <span>ID</span>
              <span className="mono">{current.id}</span>
            </div>
            <div className="settings-row">
              <span>Создан</span>
              <span className="mono">{formatDate(current.createdAt)}</span>
            </div>
            {!current.isGuest && (
              <div className="settings-row">
                <span />
                <button
                  type="button"
                  className="button button--ghost button--sm"
                  onClick={() => setShowPassword(true)}
                >
                  Изменить пароль
                </button>
              </div>
            )}
          </div>
        </section>
      )}

      <section className="section-card">
        <header className="section-card__header">
          <h3>Пользователи</h3>
          <p>{users ? `${users.length} аккаунт(ов)` : 'Загрузка…'}</p>
        </header>
        <div className="section-card__body">
          {users !== null && users.length === 0 && (
            <p className="muted">Пользователей пока нет.</p>
          )}
          {users !== null && users.length > 0 && (
            <div className="user-list">
              {users.map((u) => {
                const isCurrent = current?.id === u.id;
                return (
                  <div key={u.id} className={`user-row ${isCurrent ? 'user-row--current' : ''}`}>
                    <div className="user-row__info">
                      <span className="user-row__name">{u.username}</span>
                      {u.isGuest && <span className="badge badge--status">гость</span>}
                      {isCurrent && <span className="badge badge--ok">текущий</span>}
                      <span className="muted user-row__meta">
                        создан {formatDate(u.createdAt)}
                      </span>
                    </div>
                    <div className="user-row__actions">
                      {!isCurrent && (
                        <button
                          type="button"
                          className="button button--ghost button--sm"
                          onClick={() => handleSwitch(u)}
                          disabled={busy !== null}
                        >
                          Переключиться
                        </button>
                      )}
                      {u.id !== 'guest' && !isCurrent && (
                        <button
                          type="button"
                          className="button button--danger button--sm"
                          onClick={() => {
                            setDeleteTarget(u);
                            setDeleteConfirm('');
                            setError(null);
                          }}
                        >
                          Удалить
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {showCreate ? (
            <div className="user-create">
              <div className="field">
                <label htmlFor="new-user-name">Имя пользователя</label>
                <input
                  id="new-user-name"
                  className="input"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  autoFocus
                />
              </div>
              <div className="field">
                <label htmlFor="new-user-pass">Пароль</label>
                <input
                  id="new-user-pass"
                  className="input"
                  type="password"
                  value={newPass}
                  onChange={(e) => setNewPass(e.target.value)}
                />
              </div>
              <div className="field">
                <label htmlFor="new-user-pass2">Повторите пароль</label>
                <input
                  id="new-user-pass2"
                  className="input"
                  type="password"
                  value={newPass2}
                  onChange={(e) => setNewPass2(e.target.value)}
                />
              </div>
              <div className="form__footer">
                <button
                  type="button"
                  className="button button--ghost"
                  onClick={() => setShowCreate(false)}
                  disabled={busy !== null}
                >
                  Отмена
                </button>
                <button
                  type="button"
                  className="button button--primary"
                  onClick={handleCreate}
                  disabled={busy !== null}
                >
                  {busy === 'create' ? 'Создание…' : 'Создать'}
                </button>
              </div>
            </div>
          ) : (
            <div className="form__footer" style={{ marginTop: 14 }}>
              <button
                type="button"
                className="button button--primary"
                onClick={() => setShowCreate(true)}
              >
                + Новый пользователь
              </button>
            </div>
          )}
        </div>
      </section>

      {showPassword && current && (
        <Modal title="Изменить пароль" onClose={() => setShowPassword(false)}>
          <div className="field">
            <label htmlFor="cur-pass">Текущий пароль</label>
            <input
              id="cur-pass"
              className="input"
              type="password"
              value={curPass}
              onChange={(e) => setCurPass(e.target.value)}
              autoFocus
            />
          </div>
          <div className="field">
            <label htmlFor="new-pass-a">Новый пароль</label>
            <input
              id="new-pass-a"
              className="input"
              type="password"
              value={newPassA}
              onChange={(e) => setNewPassA(e.target.value)}
            />
          </div>
          <div className="field">
            <label htmlFor="new-pass-b">Повторите новый пароль</label>
            <input
              id="new-pass-b"
              className="input"
              type="password"
              value={newPassB}
              onChange={(e) => setNewPassB(e.target.value)}
            />
          </div>
          {error && <p className="notice notice--error">{error}</p>}
          <div className="modal__footer">
            <button
              type="button"
              className="button button--ghost"
              onClick={() => setShowPassword(false)}
              disabled={busy !== null}
            >
              Отмена
            </button>
            <button
              type="button"
              className="button button--primary"
              onClick={handlePassword}
              disabled={busy !== null || !curPass || !newPassA}
            >
              {busy === 'password' ? 'Сохранение…' : 'Сменить пароль'}
            </button>
          </div>
        </Modal>
      )}

      {deleteTarget && (
        <Modal
          title="Удалить пользователя"
          onClose={() => {
            if (busy === null) {
              setDeleteTarget(null);
              setDeleteConfirm('');
            }
          }}
        >
          <p>
            Пользователь <strong>{deleteTarget.username}</strong> будет удалён вместе со всеми
            его данными: логином и паролем, Microsoft авторизацией (если была),
            игровыми конфигурациями, версиями Minecraft, модами, сборками (modpacks),
            мирами, статистикой и резервными копиями. Действие необратимо.
          </p>
          <div className="field">
            <label htmlFor="delete-user-confirm">Введите имя пользователя для подтверждения</label>
            <input
              id="delete-user-confirm"
              className="input"
              value={deleteConfirm}
              onChange={(e) => setDeleteConfirm(e.target.value)}
              placeholder={deleteTarget.username}
              autoFocus
            />
          </div>
          <div className="modal__footer">
            <button
              type="button"
              className="button button--ghost"
              onClick={() => {
                setDeleteTarget(null);
                setDeleteConfirm('');
              }}
              disabled={busy !== null}
            >
              Отмена
            </button>
            <button
              type="button"
              className="button button--danger"
              onClick={handleDelete}
              disabled={busy !== null || deleteConfirm.trim() !== deleteTarget.username}
            >
              {busy === `delete-${deleteTarget.id}` ? 'Удаление…' : 'Удалить'}
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}
