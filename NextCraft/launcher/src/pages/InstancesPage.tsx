import EmptyState from '../components/EmptyState';
import InstanceCard from '../components/InstanceCard';
import { DEMO_INSTANCES } from '../data/demo';
import type { Instance, View } from '../types';

interface Props {
  onNavigate: (view: View, instance?: Instance | null) => void;
}

const REAL_INSTANCES: Instance[] = [];

export default function InstancesPage({ onNavigate }: Props) {
  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>Мои сборки</h1>
          <p className="muted">Игровые сборки Minecraft с изолированными модами, конфигами и мирами.</p>
        </div>
        <div className="page-header__actions">
          <button type="button" className="button button--ghost" disabled title="Импорт сборок — следующий этап">
            Импорт сборки
          </button>
          <button type="button" className="button button--ghost" onClick={() => onNavigate('settings')}>
            Настройки
          </button>
          <button type="button" className="button button--primary" onClick={() => onNavigate('new')}>
            Новая сборка
          </button>
        </div>
      </header>

      {REAL_INSTANCES.length === 0 ? (
        <EmptyState
          title="Пока нет ни одной сборки"
          description="Создайте первую игровую сборку, чтобы изолировать моды, конфиги и миры. Установка Minecraft появится на следующих этапах."
          actionLabel="Создать сборку"
          onAction={() => onNavigate('new')}
          secondaryLabel="Настройки"
          onSecondary={() => onNavigate('settings')}
        />
      ) : (
        <div className="card-grid">
          {REAL_INSTANCES.map((instance) => (
            <InstanceCard
              key={instance.id}
              instance={instance}
              onManage={(item) => onNavigate('manage', item)}
            />
          ))}
        </div>
      )}

      <section className="demo-section">
        <h2>Демо-превью интерфейса</h2>
        <p className="muted">Эти карточки показывают внешний вид и не являются установленными играми.</p>
        <div className="card-grid">
          {DEMO_INSTANCES.map((instance) => (
            <InstanceCard
              key={instance.id}
              instance={instance}
              onManage={(item) => onNavigate('manage', item)}
            />
          ))}
        </div>
      </section>
    </div>
  );
}
