import { useCallback, useEffect, useState, type ChangeEvent } from 'react';
import SectionCard from '../components/SectionCard';
import SkinMarket from '../components/SkinMarket';
import { SkinCanvas } from '../components/SkinView';
import { toastError, toastOk } from '../components/Toast';
import {
  changeLocalPassword,
  deleteAccountEverywhere,
  deleteLocalUser,
  listLocalUsers,
  logoutLocalUser,
  renameLocalUser,
  setGuestName,
  setSkinModel,
  switchLocalUser,
} from '../api';
import { loadImage, loadSkin, readDataUrl, saveSkin, syncSkin } from '../skin';
import type { AuthStatus, GuestProfile, UserInfo } from '../types';

interface Props {
  user: UserInfo;
  guest: GuestProfile | null;
  auth: AuthStatus | null;
  onGuestChanged: (profile: GuestProfile) => void;
  /** Re-reads the active user after a rename, switch or logout. */
  onUserChanged: () => void;
}

export default function AccountPage({ user, guest, auth, onGuestChanged, onUserChanged }: Props) {
  const [users, setUsers] = useState<UserInfo[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [skin, setSkin] = useState(() => loadSkin(user.id));
  // A skin being tried on; nothing is saved until «Надеть».
  const [preview, setPreview] = useState<string | null>(null);
  const [guestName, setGuestNameValue] = useState('');
  const [login, setLogin] = useState(user.username);
  const [loginPass, setLoginPass] = useState('');
  const [curPass, setCurPass] = useState('');
  const [newPass, setNewPass] = useState('');
  const [newPass2, setNewPass2] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<UserInfo | null>(null);
  const [deleteConfirm, setDeleteConfirm] = useState('');
  const [deletePass, setDeletePass] = useState('');
  const [tab, setTab] = useState('nick');

  const refresh = useCallback(() => {
    listLocalUsers().then(setUsers).catch(() => setUsers([]));
  }, []);

  useEffect(refresh, [refresh]);
  useEffect(() => setGuestNameValue(guest?.name ?? ''), [guest?.name]);

  const act = async (fn: () => Promise<unknown>, okMessage: string) => {
    setBusy(true);
    try {
      await fn();
      toastOk(okMessage);
      refresh();
      return true;
    } catch (err) {
      toastError(String(err));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const chooseSkin = (url: string) => {
    try {
      saveSkin(user.id, url);
      setSkin(url);
      setPreview(null);
      syncSkin(user.id)
        .then(() => toastOk('Скин надет: появится при следующем запуске игры'))
        .catch((err) => toastError(String(err)));
    } catch {
      toastError('Не удалось сохранить скин: хранилище переполнено.');
    }
  };

  const uploadSkin = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (!file) return;
    try {
      const url = await readDataUrl(file);
      const image = await loadImage(url);
      if (image.width !== 64 || (image.height !== 64 && image.height !== 32)) {
        throw new Error('скин должен быть PNG размером 64×64 или 64×32');
      }
      chooseSkin(url);
    } catch (err) {
      toastError(String(err));
    }
  };

  const changeLogin = async () => {
    const ok = await act(() => renameLocalUser(user.id, loginPass, login), 'Логин изменён');
    if (ok) {
      setLoginPass('');
      onUserChanged();
    }
  };

  const changePassword = async () => {
    const min = user.online ? 8 : 6;
    if (newPass.length < min) return toastError(`Новый пароль должен быть не короче ${min} символов.`);
    if (newPass !== newPass2) return toastError('Новые пароли не совпадают.');
    if (await act(() => changeLocalPassword(user.id, curPass, newPass), 'Пароль изменён')) {
      setCurPass('');
      setNewPass('');
      setNewPass2('');
    }
  };

  const removeAccount = async () => {
    if (!deleteTarget) return;
    const message = `Аккаунт «${deleteTarget.username}» удалён вместе со всеми данными`;
    if (await act(() => deleteLocalUser(deleteTarget.id, deleteConfirm), message)) {
      setDeleteTarget(null);
    }
  };

  const removeEverywhere = async () => {
    if (!deleteTarget) return;
    const message = `Аккаунт «${deleteTarget.username}» полностью удалён`;
    if (await act(() => deleteAccountEverywhere(deleteTarget.id, deletePass), message)) {
      setDeleteTarget(null);
      setDeletePass('');
    }
  };

  const field = (label: string, value: string, onChange: (v: string) => void, type = 'text') => (
    <label className="settings-row">
      <span>{label}</span>
      <input className="input input--sm account-input" type={type} value={value} onChange={(e) => onChange(e.target.value)} />
    </label>
  );

  const otherUsers = (users ?? []).filter((u) => !u.isGuest);
  const microsoft = auth?.phase === 'signed_in' && auth.profile ? auth.profile.name : null;

  const gameName = microsoft ?? guest?.name ?? 'Player';
  const tabs = [
    ['nick', 'Ник в игре'],
    ...(user.isGuest ? [] : [...(user.online ? [] : [['login', 'Логин']]), ['password', 'Пароль']]),
    ['accounts', 'Аккаунты'],
  ];
  const submit = (label: string, onClick: () => void, disabled: boolean) => (
    <div className="form__footer">
      <button type="button" className="button button--primary" onClick={onClick} disabled={busy || disabled}>
        {label}
      </button>
    </div>
  );

  return (
    <div className="page page--narrow">
      <header className="page-header">
        <div>
          <h1>Аккаунт</h1>
          <p className="muted">
            {user.username} · {user.isGuest ? 'гостевой режим' : user.online ? 'аккаунт NextCraft' : 'локальная учётная запись'}
          </p>
        </div>
      </header>

      <section className="section-card profile">
        <div className="profile__skin">
          <div className="skin-picker__preview">
            <SkinCanvas skin={preview ?? skin} size={72} slim={user.skinModel === 'alex'} />
            <SkinCanvas skin={preview ?? skin} size={72} back slim={user.skinModel === 'alex'} />
          </div>
          <div className="choices" role="group" aria-label="Форма скина">
            {(['steve', 'alex'] as const).map((model) => (
              <button
                key={model}
                type="button"
                className={`button button--sm ${user.skinModel === model ? 'button--success' : 'button--ghost'}`}
                disabled={busy}
                title={model === 'steve' ? 'Широкие руки (4 пикселя)' : 'Тонкие руки (3 пикселя)'}
                onClick={async () => {
                  if (user.skinModel === model) return;
                  if (await act(() => setSkinModel(user.id, model), model === 'steve' ? 'Форма скина: Стив' : 'Форма скина: Алекс')) onUserChanged();
                }}
              >
                {model === 'steve' ? 'Стив' : 'Алекс'}
              </button>
            ))}
          </div>
          {preview && preview !== skin ? (
            <div className="choices">
              <button type="button" className="button button--primary button--sm" onClick={() => chooseSkin(preview)}>
                Надеть
              </button>
              <button type="button" className="button button--ghost button--sm" onClick={() => setPreview(null)}>
                Отменить примерку
              </button>
            </div>
          ) : (
            <label className="button button--ghost button--sm" title="PNG 64×64 или 64×32">
              Загрузить скин
              <input type="file" accept="image/png" hidden onChange={uploadSkin} />
            </label>
          )}
        </div>

        <div className="profile__body">
          <div>
            <h2 className="profile__name">{user.username}</h2>
            <p className="muted">
              Ник в игре: <strong>{gameName}</strong>
            </p>
          </div>
          <div className="chips">
            {tabs.map(([id, label]) => (
              <button key={id} type="button" className={`button button--sm ${tab === id ? 'button--success' : 'button--ghost'}`} onClick={() => setTab(id)}>
                {label}
              </button>
            ))}
          </div>

          {tab === 'nick' && (
            <div className="settings-list">
              {microsoft ? (
                <p className="muted">Вы вошли через Microsoft, ник берётся из аккаунта.</p>
              ) : (
                <>
                  {field('Новый ник', guestName, setGuestNameValue)}
                  {submit(
                    'Сохранить ник',
                    () => act(async () => onGuestChanged(await setGuestName(guestName)), 'Ник сохранён'),
                    !guestName.trim(),
                  )}
                </>
              )}
            </div>
          )}

          {tab === 'login' && (
            <div className="settings-list">
              {field('Новый логин', login, setLogin)}
              {field('Текущий пароль', loginPass, setLoginPass, 'password')}
              {submit('Изменить логин', changeLogin, !loginPass || !login.trim() || login.trim() === user.username)}
            </div>
          )}

          {tab === 'password' && (
            <div className="settings-list">
              {field('Текущий пароль', curPass, setCurPass, 'password')}
              {field('Новый пароль', newPass, setNewPass, 'password')}
              {field('Повторите пароль', newPass2, setNewPass2, 'password')}
              {submit('Изменить пароль', changePassword, !curPass || !newPass)}
            </div>
          )}

          {tab === 'accounts' && (
            <div className="settings-list">
              {users !== null && otherUsers.length === 0 && (
                <p className="muted">Локальных аккаунтов нет. Создать аккаунт можно на экране входа после выхода.</p>
              )}
              {otherUsers.map((u) => (
                <div key={u.id} className="settings-row">
                  <span>
                    {u.username}
                    {u.id === user.id && <span className="badge badge--ok" style={{ marginLeft: 8 }}>текущий</span>}
                  </span>
                  {u.id !== user.id && (
                    <span style={{ display: 'flex', gap: 8 }}>
                      <button
                        type="button"
                        className="button button--ghost button--sm"
                        disabled={busy}
                        onClick={async () => {
                          if (await act(() => switchLocalUser(u.id), `Переключено на «${u.username}»`)) onUserChanged();
                        }}
                      >
                        Переключиться
                      </button>
                      <button
                        type="button"
                        className="button button--danger button--sm"
                        disabled={busy}
                        onClick={() => {
                          setDeleteTarget(u);
                          setDeleteConfirm('');
                          setDeletePass('');
                        }}
                      >
                        Удалить
                      </button>
                    </span>
                  )}
                </div>
              ))}

              {deleteTarget && (
                <div className="panel" style={{ padding: 12 }}>
                  <p>
                    Удалить аккаунт <strong>{deleteTarget.username}</strong>? Будут удалены логин, пароль, конфигурации,
                    моды, сборки, миры и резервные копии этого аккаунта на этом компьютере. Действие необратимо.
                    {deleteTarget.online && ' Сам аккаунт NextCraft останется, и в него можно будет войти снова.'}
                  </p>
                  {field(`Введите имя «${deleteTarget.username}»`, deleteConfirm, setDeleteConfirm)}
                  {deleteTarget.online && (
                    <>
                      <p className="muted">
                        Чтобы удалить аккаунт полностью (логин и пароль на сервере тоже), введите его пароль. Войти в него
                        после этого будет нельзя.
                      </p>
                      {field('Пароль аккаунта', deletePass, setDeletePass, 'password')}
                    </>
                  )}
                  <div className="form__footer">
                    <button type="button" className="button button--ghost button--sm" onClick={() => setDeleteTarget(null)}>
                      Отмена
                    </button>
                    <button
                      type="button"
                      className="button button--danger button--sm"
                      disabled={busy || deleteConfirm.trim() !== deleteTarget.username}
                      onClick={removeAccount}
                    >
                      {deleteTarget.online ? 'Удалить с этого компьютера' : 'Удалить навсегда'}
                    </button>
                    {deleteTarget.online && (
                      <button
                        type="button"
                        className="button button--danger button--sm"
                        disabled={busy || deleteConfirm.trim() !== deleteTarget.username || !deletePass}
                        onClick={removeEverywhere}
                      >
                        Удалить полностью
                      </button>
                    )}
                  </div>
                </div>
              )}

              <div className="settings-row">
                <span />
                <button
                  type="button"
                  className="button button--ghost button--sm"
                  disabled={busy}
                  onClick={async () => {
                    if (await act(logoutLocalUser, 'Выход выполнен')) onUserChanged();
                  }}
                >
                  Выйти из аккаунта
                </button>
              </div>
              <p className="muted">
                {user.online
                  ? 'Этот аккаунт зарегистрирован на сервере NextCraft: на другом компьютере входите с тем же логином и паролем.'
                  : 'Этот аккаунт существует только на этом компьютере.'}
              </p>
            </div>
          )}
        </div>
      </section>

      <SectionCard
        title="Облачное хранилище"
        description="Миры и сборки будут храниться в облаке и доступны на любом компьютере после входа в аккаунт."
      >
        <div className="settings-row">
          <span>
            <span className="badge badge--warn">В разработке</span> Платная функция
          </span>
          <button type="button" className="button button--ghost button--sm" disabled>
            Подключить
          </button>
        </div>
      </SectionCard>

      <SectionCard title="Каталог скинов" description="Нажмите на скин, чтобы примерить его, затем «Надеть».">
        <SkinMarket
          selected={preview ?? skin}
          onTryOn={(url) => {
            setPreview(url);
            document.querySelector('.main')?.scrollTo({ top: 0, behavior: 'smooth' });
          }}
        />
      </SectionCard>
    </div>
  );
}
