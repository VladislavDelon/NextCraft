import type { GameType, Instance, InstanceStatus, LoaderType } from '../types';

const GAME_LABELS: Record<GameType, string> = {
  minecraft_original: 'Minecraft Original',
  nextcraft_engine: 'NextCraft Engine',
};

const STATUS_LABELS: Record<InstanceStatus, string> = {
  not_installed: 'Не установлена',
  in_development: 'В разработке',
  installed: 'Установлена',
};

const LOADER_LABELS: Record<LoaderType, string> = {
  vanilla: 'Vanilla',
  neoforge: 'NeoForge',
  fabric: 'Fabric',
};

interface Props {
  instance: Instance;
  onManage: (instance: Instance) => void;
  onPlay: (instance: Instance) => void;
  onRename: (instance: Instance) => void;
  onDuplicate: (instance: Instance) => void;
  onDelete: (instance: Instance) => void;
  onActivate?: (instance: Instance) => void;
  isActive?: boolean;
}

function versionLine(instance: Instance): string {
  if (instance.game_type === 'nextcraft_engine') {
    return 'Собственный движок NextCraft';
  }
  const loader = instance.loader_type ? LOADER_LABELS[instance.loader_type] : '—';
  const loaderVersion = instance.loader_version ? ` ${instance.loader_version}` : '';
  return `Minecraft ${instance.minecraft_version ?? '—'} · ${loader}${loaderVersion}`;
}

export default function InstanceCard({ instance, onManage, onPlay, onRename, onDuplicate, onDelete, onActivate, isActive }: Props) {
  const isEngine = instance.game_type === 'nextcraft_engine';
  return (
    <article title={instance.game_directory} className={`instance-card instance-card--art instance-card--${isEngine ? 'engine' : instance.loader_type} ${isActive ? 'instance-card--active' : ''}`}>
      <div className="instance-card__top">
        <div>
          <h3>{instance.name}</h3>
          <p className="muted">{versionLine(instance)}</p>
        </div>
        <div className="instance-card__badges">
          {isActive && <span className="badge badge--success">Активна</span>}
          <span className={`badge ${isEngine ? 'badge--engine' : 'badge--original'}`}>
            {GAME_LABELS[instance.game_type]}
          </span>
          <span className="badge badge--status">{STATUS_LABELS[instance.status]}</span>
        </div>
      </div>
      <div className="instance-card__actions">
        <button
          type="button"
          className="button button--primary button--sm"
          onClick={() => onPlay(instance)}
          title={isEngine ? 'Открыть раздел NextCraft Engine' : 'Запустить игру'}
        >
          Играть
        </button>
        {onActivate && !isEngine && (
          <button
            type="button"
            className={`button button--sm ${isActive ? 'button--success' : 'button--ghost'}`}
            onClick={() => onActivate(instance)}
            title={isActive ? 'Деактивировать' : 'Активировать для установки модов'}
          >
            {isActive ? 'Активна' : 'Активировать'}
          </button>
        )}
        <button type="button" className="button button--ghost button--sm" onClick={() => onManage(instance)}>
          Управление
        </button>
      </div>
      <div className="instance-card__actions instance-card__actions--secondary">
        <button type="button" className="button button--ghost button--sm" onClick={() => onRename(instance)}>
          Переименовать
        </button>
        <button type="button" className="button button--ghost button--sm" onClick={() => onDuplicate(instance)}>
          Копировать
        </button>
        <button type="button" className="button button--danger button--sm" onClick={() => onDelete(instance)}>
          Удалить
        </button>
      </div>
    </article>
  );
}
