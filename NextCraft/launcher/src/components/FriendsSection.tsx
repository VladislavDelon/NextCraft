import { useCallback, useEffect, useState } from 'react';
import SectionCard from './SectionCard';
import { toastError, toastOk } from './Toast';
import {
  friendAccept,
  friendDecline,
  friendInvite,
  friendRemove,
  friendRequest,
  friendsList,
  invitesList,
  type FriendList,
  type GameInvite,
} from '../api';

function ago(ms: number): string {
  const min = Math.max(0, Math.round((Date.now() - ms) / 60000));
  if (min < 1) return 'только что';
  if (min < 60) return `${min} мин назад`;
  const h = Math.round(min / 60);
  if (h < 24) return `${h} ч назад`;
  return `${Math.round(h / 24)} дн назад`;
}

/** Friends, requests and game invites of the online NextCraft account. */
export default function FriendsSection({ online }: { online: boolean }) {
  const [list, setList] = useState<FriendList | null>(null);
  const [invites, setInvites] = useState<GameInvite[]>([]);
  const [nick, setNick] = useState('');
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(() => {
    if (!online) return;
    friendsList()
      .then(setList)
      .catch((err) => toastError(String(err)));
    invitesList()
      .then((r) => setInvites(r.invites ?? []))
      .catch(() => {});
  }, [online]);

  useEffect(() => {
    refresh();
    const timer = window.setInterval(refresh, 60_000);
    return () => window.clearInterval(timer);
  }, [refresh]);

  const act = async (fn: () => Promise<unknown>, ok: string) => {
    setBusy(true);
    try {
      await fn();
      toastOk(ok);
      refresh();
    } catch (err) {
      toastError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const add = () => {
    const name = nick.trim();
    if (!name) return;
    void act(() => friendRequest(name), `Заявка отправлена «${name}»`);
    setNick('');
  };

  const invite = (login: string) => {
    void act(() => friendInvite(login, 'Заходи в игру!'), `Приглашение отправлено «${login}»`);
  };

  return (
    <SectionCard
      title="Друзья"
      description="Добавляйте игроков по логину аккаунта NextCraft и зовите их в игру."
    >
      {!online ? (
        <p className="muted">
          Друзья и приглашения работают с аккаунтом NextCraft — войдите в онлайн-аккаунт, чтобы
          пользоваться ими.
        </p>
      ) : (
        <div className="settings-list">
          <div className="settings-row">
            <input
              className="input input--sm account-input"
              type="text"
              placeholder="Логин игрока"
              value={nick}
              onChange={(e) => setNick(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && add()}
            />
            <button
              type="button"
              className="button button--primary button--sm"
              disabled={busy || !nick.trim()}
              onClick={add}
            >
              В друзья
            </button>
          </div>

          {list === null && <p className="muted">Загрузка…</p>}

          {(list?.incoming.length ?? 0) > 0 && (
            <>
              <p className="muted">Заявки в друзья:</p>
              {list?.incoming.map((f) => (
                <div key={f.login} className="settings-row">
                  <span>
                    {f.login} <span className="muted">{ago(f.since)}</span>
                  </span>
                  <span style={{ display: 'flex', gap: 8 }}>
                    <button
                      type="button"
                      className="button button--primary button--sm"
                      disabled={busy}
                      onClick={() => void act(() => friendAccept(f.login), `«${f.login}» теперь в друзьях`)}
                    >
                      Принять
                    </button>
                    <button
                      type="button"
                      className="button button--ghost button--sm"
                      disabled={busy}
                      onClick={() => void act(() => friendDecline(f.login), 'Заявка отклонена')}
                    >
                      Отклонить
                    </button>
                  </span>
                </div>
              ))}
            </>
          )}

          {(list?.friends.length ?? 0) > 0 && (
            <>
              <p className="muted">Ваши друзья:</p>
              {list?.friends.map((f) => (
                <div key={f.login} className="settings-row">
                  <span>{f.login}</span>
                  <span style={{ display: 'flex', gap: 8 }}>
                    <button
                      type="button"
                      className="button button--ghost button--sm"
                      disabled={busy}
                      onClick={() => invite(f.login)}
                    >
                      Пригласить в игру
                    </button>
                    <button
                      type="button"
                      className="button button--danger button--sm"
                      disabled={busy}
                      onClick={() => void act(() => friendRemove(f.login), `«${f.login}» удалён из друзей`)}
                    >
                      Удалить
                    </button>
                  </span>
                </div>
              ))}
            </>
          )}

          {(list?.outgoing.length ?? 0) > 0 && (
            <>
              <p className="muted">Ожидают ответа:</p>
              {list?.outgoing.map((f) => (
                <div key={f.login} className="settings-row">
                  <span>
                    {f.login} <span className="badge badge--warn">ожидает</span>
                  </span>
                  <button
                    type="button"
                    className="button button--ghost button--sm"
                    disabled={busy}
                    onClick={() => void act(() => friendRemove(f.login), 'Заявка отозвана')}
                  >
                    Отозвать
                  </button>
                </div>
              ))}
            </>
          )}

          {invites.length > 0 && (
            <>
              <p className="muted">Приглашения в игру:</p>
              {invites.map((inv) => (
                <div key={inv.id} className="settings-row">
                  <span>
                    <strong>{inv.fromLogin}</strong>
                    {inv.text ? `: ${inv.text}` : ' зовёт в игру'}{' '}
                    <span className="muted">{ago(inv.sentAt)}</span>
                  </span>
                </div>
              ))}
            </>
          )}

          {list !== null &&
            list.friends.length === 0 &&
            list.incoming.length === 0 &&
            list.outgoing.length === 0 && (
              <p className="muted">Пока пусто — отправьте первую заявку по логину игрока.</p>
            )}
        </div>
      )}
    </SectionCard>
  );
}
