import type { Instance } from '../types';

const LOADER_LABELS: Record<Instance['loaderType'], string> = {
  vanilla: 'Vanilla',
  neoforge: 'NeoForge',
  fabric: 'Fabric',
};

interface Props {
  instance: Instance;
  onManage: (instance: Instance) => void;
  onPlay?: (instance: Instance) => void;
}

export default function InstanceCard({ instance, onManage, onPlay }: Props) {
  const canPlay = !instance.demo && Boolean(onPlay);
  return (
    <article className="instance-card">
      <div className="instance-card__top">
        <div>
          <h3>{instance.name}</h3>
          <p className="muted">
            Minecraft {instance.minecraftVersion} · {LOADER_LABELS[instance.loaderType]} {instance.loaderVersion}
          </p>
        </div>
        {instance.demo && <span className="badge badge--demo">Демо</span>}
      </div>
      <div className="instance-card__meta mono">{instance.installDir}</div>
      <div className="instance-card__actions">
        <button
          type="button"
          className="button button--primary"
          disabled={!canPlay}
          title={instance.demo ? 'Запуск будет доступен после установки Minecraft' : undefined}
          onClick={() => onPlay?.(instance)}
        >
          Играть
        </button>
        <button type="button" className="button button--ghost" onClick={() => onManage(instance)}>
          Управление
        </button>
      </div>
    </article>
  );
}
