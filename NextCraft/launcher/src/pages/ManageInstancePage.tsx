import { useState } from 'react';
import EmptyState from '../components/EmptyState';
import type { Instance } from '../types';

interface Props {
  instance: Instance | null;
  onBack: () => void;
}

const TABS = ['Моды', 'Конфиги', 'Миры', 'Логи', 'Настройки'] as const;
type Tab = (typeof TABS)[number];

export default function ManageInstancePage({ instance, onBack }: Props) {
  const [tab, setTab] = useState<Tab>('Моды');

  if (!instance) {
    return (
      <div className="page">
        <EmptyState
          title="Сборка не выбрана"
          description="Откройте карточку сборки на экране «Мои сборки», чтобы управлять её модами, конфигами, мирами и логами."
          actionLabel="К сборкам"
          onAction={onBack}
        />
      </div>
    );
  }

  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>{instance.name}</h1>
          <p className="muted">
            Minecraft {instance.minecraftVersion} · {instance.loaderType} {instance.loaderVersion}
          </p>
        </div>
        <button type="button" className="button button--ghost" onClick={onBack}>
          ← К сборкам
        </button>
      </header>

      {instance.demo && (
        <div className="notice">Демо-сборка: содержимое вкладок не является реальными данными игры.</div>
      )}

      <div className="tabs" role="tablist">
        {TABS.map((item) => (
          <button
            key={item}
            type="button"
            role="tab"
            aria-selected={tab === item}
            className={`tab ${tab === item ? 'tab--active' : ''}`}
            onClick={() => setTab(item)}
          >
            {item}
          </button>
        ))}
      </div>

      <div className="panel tab-panel">
        {tab === 'Моды' && (
          <EmptyState
            title="Модов пока нет"
            description="Управление JAR-модами, проверка зависимостей и совместимости появятся на Stage L6. Сейчас каталог Modrinth/CurseForge не подключён."
          />
        )}
        {tab === 'Конфиги' && (
          <EmptyState title="Конфиги" description="Здесь будут файлы конфигурации сборки после появления реальных instances." />
        )}
        {tab === 'Миры' && (
          <EmptyState title="Миры" description="Сохранения будут показываться из gameDir сборки после установки Minecraft." />
        )}
        {tab === 'Логи' && (
          <EmptyState title="Логи" description="Просмотр latest.log и crash-reports появится вместе с запуском игры." />
        )}
        {tab === 'Настройки' && (
          <div className="settings-list">
            <div className="settings-row">
              <span>Имя</span>
              <span className="mono">{instance.name}</span>
            </div>
            <div className="settings-row">
              <span>Minecraft</span>
              <span className="mono">{instance.minecraftVersion}</span>
            </div>
            <div className="settings-row">
              <span>Загрузчик</span>
              <span className="mono">
                {instance.loaderType} {instance.loaderVersion}
              </span>
            </div>
            <div className="settings-row">
              <span>Папка</span>
              <span className="mono">{instance.installDir}</span>
            </div>
            <div className="settings-row">
              <span>Движок</span>
              <span className="mono">{instance.engine ?? 'standard'}</span>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
