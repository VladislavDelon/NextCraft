import { useCallback, useEffect, useState } from 'react';
import { SkinCanvas } from './SkinView';
import { toastError } from './Toast';
import { hasBody, loadImage } from '../skin';

interface Props {
  selected: string;
  onTryOn: (url: string) => void;
}

/** Public skins from MineSkin, plus the skin of any licensed player by name. */
export default function SkinMarket({ selected, onTryOn }: Props) {
  const [skins, setSkins] = useState<string[]>([]);
  const [after, setAfter] = useState<string | undefined>();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [nickname, setNickname] = useState('');

  const load = useCallback(async (cursor?: string) => {
    setLoading(true);
    setError(null);
    try {
      const url = `https://api.mineskin.org/v2/skins?size=48${cursor ? `&after=${cursor}` : ''}`;
      const response = await fetch(url);
      if (!response.ok) throw new Error(`MineSkin ответил ${response.status}`);
      const data: { skins: { texture: string }[]; pagination: { next?: { after?: string } } } = await response.json();
      const all = data.skins.map((s) => `https://textures.minecraft.net/texture/${s.texture}`);
      const wearable = await Promise.all(all.map((skin) => hasBody(skin).catch(() => false)));
      const urls = all.filter((_, i) => wearable[i]);
      setSkins((prev) => [...new Set([...(cursor ? prev : []), ...urls])]);
      setAfter(data.pagination.next?.after);
    } catch (err) {
      setError(`Не удалось загрузить каталог: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const findPlayer = async () => {
    const name = nickname.trim();
    if (!/^\w{2,16}$/.test(name)) return toastError('Ник: 2–16 латинских букв, цифр или «_».');
    const url = `https://minotar.net/skin/${name}`;
    try {
      await loadImage(url);
      onTryOn(url);
    } catch {
      toastError(`Игрок «${name}» не найден.`);
    }
  };

  return (
    <div className="settings-list">
      <div className="toolbar">
        <input
          className="input toolbar__search"
          placeholder="Ник игрока, например Notch"
          value={nickname}
          onChange={(e) => setNickname(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && findPlayer()}
        />
        <button type="button" className="button button--ghost" onClick={findPlayer} disabled={!nickname.trim()}>
          Найти по нику
        </button>
        <button type="button" className="button button--ghost" onClick={() => load()} disabled={loading}>
          Обновить список
        </button>
      </div>
      {error && <p className="notice notice--error">{error}</p>}
      <div className="skin-market">
        {skins.map((url) => (
          <button
            key={url}
            type="button"
            className={`choice ${selected === url ? 'choice--active' : ''}`}
            title="Примерить"
            onClick={() => onTryOn(url)}
          >
            <SkinCanvas skin={url} size={40} />
          </button>
        ))}
      </div>
      {loading && <p className="muted">Загрузка…</p>}
      {after && !loading && (
        <button type="button" className="button button--ghost" onClick={() => load(after)}>
          Показать ещё
        </button>
      )}
      <p className="muted">
        Скины из открытого каталога MineSkin: это последние загрузки пользователей, без отбора и рейтинга.
      </p>
    </div>
  );
}
