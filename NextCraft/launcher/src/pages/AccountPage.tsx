import { useCallback, useEffect, useState, type ChangeEvent } from 'react';
import CapeMarket from '../components/CapeMarket';
import FriendsSection from '../components/FriendsSection';
import SectionCard from '../components/SectionCard';
import Skin3D from '../components/Skin3D';
import SkinMarket from '../components/SkinMarket';
import { toastError, toastOk } from '../components/Toast';
import {
  capeUnlocked,
  changeLocalPassword,
  clearCape,
  deleteAccountEverywhere,
  deleteLocalUser,
  getPhonk,
  listLocalUsers,
  logoutLocalUser,
  playerCape,
  renameLocalUser,
  setCape as saveCape,
  setGuestName,
  setPhonk,
  setSkinModel,
  switchLocalUser,
  unlockCape,
} from '../api';
import { loadImage, loadSkin, readDataUrl, saveSkin, syncSkin } from '../skin';
import { loadUiPrefs, PHONK_TRACK, saveUiPrefs, UI_PREFS_EVENT, type UiPrefs } from '../uiPrefs';
import type { AuthStatus, GuestProfile, UserInfo } from '../types';

const capeUrl = (png: number[]): string => {
  let binary = '';
  for (const byte of png) binary += String.fromCharCode(byte);
  return `data:image/png;base64,${btoa(binary)}`;
};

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
  const [cape, setCape] = useState<string | null>(null);
  /** Catalog file of the worn cape; null when it is a custom upload. */
  const [capeFile, setCapeFile] = useState<string | null>(null);
  const [capeOwned, setCapeOwned] = useState(false);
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
  const [phonk, setPhonkState] = useState(() => loadUiPrefs().phonk);

  // Music preferences from before phonk mode, restored when it is switched off.
  const PHONK_BACKUP = 'nextcraft.phonk-backup';

  const refresh = useCallback(() => {
    listLocalUsers().then(setUsers).catch(() => setUsers([]));
  }, []);

  useEffect(refresh, [refresh]);
  useEffect(() => setGuestNameValue(guest?.name ?? ''), [guest?.name]);
  useEffect(() => {
    playerCape()
      .then((png) => setCape(png?.length ? capeUrl(png) : null))
      .catch(() => {});
    capeUnlocked()
      .then(setCapeOwned)
      .catch(() => {});
  }, []);
  useEffect(() => {
    const sync = () => setPhonkState(loadUiPrefs().phonk);
    window.addEventListener(UI_PREFS_EVENT, sync);
    return () => window.removeEventListener(UI_PREFS_EVENT, sync);
  }, []);
  useEffect(() => {
    // The Rust flag is the source the launch path reads; on first load after
    // an update it may differ from the saved prefs, so Rust wins.
    getPhonk()
      .then((on) => {
        if (on !== loadUiPrefs().phonk) saveUiPrefs({ ...loadUiPrefs(), phonk: on });
      })
      .catch(() => {});
  }, []);

  const togglePhonk = async (on: boolean) => {
    const prefs = loadUiPrefs();
    let next: UiPrefs;
    if (on) {
      localStorage.setItem(
        PHONK_BACKUP,
        JSON.stringify({ music: prefs.music, musicVolume: prefs.musicVolume, musicMode: prefs.musicMode, musicTrack: prefs.musicTrack }),
      );
      next = { ...prefs, phonk: true, music: true, musicMode: 'repeat', musicTrack: PHONK_TRACK };
    } else {
      let prev: Partial<UiPrefs> = {};
      try {
        prev = JSON.parse(localStorage.getItem(PHONK_BACKUP) ?? '{}') as Partial<UiPrefs>;
      } catch {
        prev = {};
      }
      next = { ...prefs, ...prev, phonk: false };
    }
    saveUiPrefs(next);
    try {
      await setPhonk(on);
      toastOk(on ? 'Phonk режим: включён' : 'Phonk режим: выключен');
    } catch (err) {
      toastError(String(err));
    }
  };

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

  const uploadCape = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (!file) return;
    try {
      const url = await readDataUrl(file);
      await loadImage(url);
      const bytes = Uint8Array.from(atob(url.split(',')[1]), (c) => c.charCodeAt(0));
      await saveCape(Array.from(bytes));
      setCape(url);
      setCapeFile(null);
      toastOk('Плащ надет: появится при следующем запуске игры');
    } catch (err) {
      toastError(String(err));
    }
  };

  const tryCape = async (file: string) => {
    try {
      const response = await fetch(`/capes/${file}`);
      if (!response.ok) throw new Error(`не найден файл плаща: ${response.status}`);
      const bytes = new Uint8Array(await response.arrayBuffer());
      await saveCape(Array.from(bytes));
      setCape(`/capes/${file}`);
      setCapeFile(file);
      toastOk('Плащ примерен');
    } catch (err) {
      toastError(String(err));
    }
  };

  const buyCapes = async () => {
    try {
      // Test purchase: the real shop flow is still in development.
      await unlockCape();
      setCapeOwned(true);
      toastOk('Функция плащей активирована (тестовая покупка)');
    } catch (err) {
      toastError(String(err));
    }
  };

  const removeCape = async () => {
    try {
      await clearCape();
      setCape(null);
      setCapeFile(null);
      toastOk('Плащ снят');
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
          <p className="muted">{user.username}</p>
        </div>
      </header>

      <section className="section-card profile">
        <div className="profile__skin">
          <div className="skin-picker__preview">
            <Skin3D skin={preview ?? skin} cape={cape} slim={user.skinModel === 'alex'} />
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

          <div className="phonk-toggle">
            <span className="phonk-toggle__label">
              <strong>#PHONKMODE</strong>
            </span>
            <input
              type="checkbox"
              className="switch"
              checked={phonk}
              onChange={(e) => void togglePhonk(e.target.checked)}
            />
          </div>
        </div>
      </section>

      <FriendsSection online={user.online && !user.isGuest} />

      <SectionCard
        title="Плащ"
        description="Примеряйте плащи бесплатно — в игре плащ появится, если функция куплена."
      >
        <div className="settings-row">
          <span>
            {capeOwned ? (
              <span className="badge badge--ok">Куплено</span>
            ) : (
              <span className="badge badge--warn">Платная функция</span>
            )}{' '}
            {cape ? (
              <span className="cape-crop cape-crop--card">
                <img src={cape} alt="Плащ" />
              </span>
            ) : (
              <span className="muted">Плащ не выбран</span>
            )}
          </span>
          <span style={{ display: 'flex', gap: 8 }}>
            {!capeOwned && (
              <button type="button" className="button button--primary button--sm" onClick={buyCapes}>
                Купить
              </button>
            )}
            <label className="button button--ghost button--sm" title="PNG 64×32">
              {cape ? 'Заменить плащ' : 'Загрузить плащ'}
              <input type="file" accept="image/png" hidden onChange={uploadCape} />
            </label>
            {cape && (
              <button type="button" className="button button--danger button--sm" onClick={removeCape}>
                Снять
              </button>
            )}
          </span>
        </div>
        {!capeOwned && cape && (
          <p className="muted">Плащ примерен, но в игре не появится — функция не куплена.</p>
        )}
        <p className="muted" style={{ marginBottom: 4 }}>Каталог плащей — нажмите, чтобы примерить:</p>
        <CapeMarket wornFile={capeFile} onTryOn={tryCape} />
      </SectionCard>

      <SectionCard
        title="Магазин NextCraft"
        description="Плащи, скины, облачное хранилище и другие услуги — как в магазине на сайте."
      >
        <div className="settings-row">
          <span>
            <span className="badge badge--warn">В разработке</span> Магазин скоро появится — следите
            за обновлениями лаунчера.
          </span>
          <button type="button" className="button button--ghost button--sm" disabled>
            Открыть
          </button>
        </div>
      </SectionCard>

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
