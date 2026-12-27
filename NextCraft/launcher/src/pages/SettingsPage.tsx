import { useEffect, useState } from 'react';
import SectionCard from '../components/SectionCard';
import { ensureDataDir, legacyDataInfo, migrateLegacyData, setGuestName } from '../api';
import type {
  AuthStatus,
  DataDirInfo,
  GuestProfile,
  LegacyDataInfo,
  MigrationReport,
} from '../types';

interface Props {
  dataDir: DataDirInfo | null;
  onDataDirChanged: () => void;
  guest?: GuestProfile | null;
  onGuestChanged?: (profile: GuestProfile) => void;
  auth?: AuthStatus | null;
  onAuthChanged?: () => void;
}

type SettingsTab = 'general' | 'account' | 'java' | 'storage' | 'diagnostics';

const TABS: { id: SettingsTab; label: string }[] = [
  { id: 'general', label: 'Общие' },
  { id: 'account', label: 'Аккаунт' },
  { id: 'java', label: 'Java и память' },
  { id: 'storage', label: 'Хранилище' },
  { id: 'diagnostics', label: 'Диагностика' },
];

export default function SettingsPage({
  dataDir,
  onDataDirChanged,
  guest,
  onGuestChanged,
  auth,
}: Props) {
  const [tab, setTab] = useState<SettingsTab>('general');
  const [ensuring, setEnsuring] = useState(false);
  const [guestName, setGuestNameValue] = useState('');
  const [guestSaving, setGuestSaving] = useState(false);
  const [guestMessage, setGuestMessage] = useState<string | undefined>();
  const [guestError, setGuestError] = useState<string | undefined>();
  const [message, setMessage] = useState<string | undefined>();
  const [error, setError] = useState<string | undefined>();
  const [legacy, setLegacy] = useState<LegacyDataInfo | null>(null);
  const [migrating, setMigrating] = useState(false);
  const [migrationResult, setMigrationResult] = useState<MigrationReport | null>(null);

  useEffect(() => {
    legacyDataInfo()
      .then(setLegacy)
      .catch(() => setLegacy(null));
  }, []);

  useEffect(() => {
    setGuestNameValue(guest?.name ?? '');
  }, [guest?.name]);

  const handleSaveGuest = async () => {
    setGuestSaving(true);
    setGuestError(undefined);
    setGuestMessage(undefined);
    try {
      const profile = await setGuestName(guestName);
      onGuestChanged?.(profile);
      setGuestMessage('Имя гостя сохранено.');
    } catch (err) {
      setGuestError(String(err));
    } finally {
      setGuestSaving(false);
    }
  };

  const handleEnsure = async () => {
    setEnsuring(true);
    setError(undefined);
    setMessage(undefined);
    try {
      const result = await ensureDataDir();
      setMessage(
        result.rootExisted
          ? `Структура уже существовала: ${result.path}`
          : `Создано каталогов: ${result.createdDirs.length}. Путь: ${result.path}`,
      );
      onDataDirChanged();
    } catch (err) {
      setError(String(err));
    } finally {
      setEnsuring(false);
    }
  };

  const handleMigrate = async () => {
    setMigrating(true);
    setError(undefined);
    setMigrationResult(null);
    try {
      const report = await migrateLegacyData();
      setMigrationResult(report);
      setLegacy(await legacyDataInfo().catch(() => null));
      onDataDirChanged();
    } catch (err) {
      setError(String(err));
    } finally {
      setMigrating(false);
    }
  };

  return (
    <div className="page page--narrow">
      <header className="page-header">
        <div>
          <h1>Настройки</h1>
          <p className="muted">Параметры Launcher и системы.</p>
        </div>
      </header>

      <div className="tabs">
        {TABS.map((t) => (
          <button
            key={t.id}
            type="button"
            className={`tab ${tab === t.id ? 'tab--active' : ''}`}
            onClick={() => setTab(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {tab === 'general' && (
        <>
          <SectionCard title="Общие" description="Язык и базовые параметры интерфейса.">
            <div className="settings-list">
              <label className="settings-row">
                <span>Язык</span>
                <select className="select select--sm" disabled>
                  <option>Русский</option>
                  <option>English</option>
                </select>
              </label>
              <label className="settings-row">
                <span>Тема</span>
                <select className="select select--sm" defaultValue="dark">
                  <option value="dark">Тёмная</option>
                </select>
              </label>
            </div>
          </SectionCard>

          <SectionCard title="Внешний вид" description="Акценты и плотность интерфейса.">
            <div className="settings-list">
              <label className="settings-row">
                <span>Акцент</span>
                <select className="select select--sm" disabled>
                  <option>NextCraft Blue</option>
                </select>
              </label>
              <label className="settings-row">
                <span>Анимации</span>
                <input type="checkbox" defaultChecked disabled />
              </label>
            </div>
          </SectionCard>
        </>
      )}

      {tab === 'account' && (
        <SectionCard
          title="Аккаунт"
          description="Локальная учётная запись NextCraft и Microsoft Authentication."
        >
          <div className="settings-list">
            <div className="settings-row">
              <span>Режим</span>
              <span className="mono">
                {auth?.phase === 'signed_in' && auth.profile
                  ? `Microsoft: ${auth.profile.name}`
                  : 'Гостевой режим'}
              </span>
            </div>
            {auth?.phase !== 'signed_in' && (
              <>
                <div className="settings-row">
                  <span>Имя гостя</span>
                  <input
                    className="input input--sm"
                    style={{ maxWidth: '220px' }}
                    value={guestName}
                    onChange={(e) => setGuestNameValue(e.target.value)}
                    placeholder="Player"
                  />
                </div>
                <div className="settings-row">
                  <span />
                  <button
                    type="button"
                    className="button button--ghost"
                    onClick={handleSaveGuest}
                    disabled={guestSaving || guestName.trim().length === 0}
                  >
                    {guestSaving ? 'Сохранение…' : 'Сохранить имя'}
                  </button>
                </div>
                {guestMessage && <p className="notice notice--ok">{guestMessage}</p>}
                {guestError && <p className="notice notice--error">{guestError}</p>}
                <p className="muted">
                  Игровой профиль хранится в data/guest.json. Вход через Microsoft остаётся доступным
                  в карточке сборки Minecraft Original.
                </p>
              </>
            )}
          </div>
        </SectionCard>
      )}

      {tab === 'java' && (
        <SectionCard
          title="Java и производительность"
          description="Детект и установка Java, режимы памяти AUTO/MANUAL и системная информация."
        >
          <div className="settings-list">
            <p className="muted">Java Runtime и настройка памяти сейчас доступны через отдельные страницы. В будущем они будут интегрированы сюда.</p>
          </div>
        </SectionCard>
      )}

      {tab === 'storage' && (
        <>
          <SectionCard
            title="Папки"
            description="Portable data directory: папка data рядом с исполняемым файлом лаунчера. Все игровые данные (Java, версии, библиотеки, assets, моды, миры, логи) хранятся внутри неё — лаунчер можно переносить на другой диск или компьютер."
          >
            <div className="settings-list">
              <div className="settings-row">
                <span>Data dir</span>
                <span className="mono">{dataDir ? dataDir.path : 'Загрузка…'}</span>
              </div>
              <div className="settings-row">
                <span>Существует</span>
                <span className="mono">{dataDir ? (dataDir.exists ? 'да' : 'нет') : '—'}</span>
              </div>
              <div className="settings-row">
                <span />
                <button type="button" className="button button--primary" onClick={handleEnsure} disabled={ensuring}>
                  {ensuring ? 'Создание…' : 'Создать структуру данных'}
                </button>
              </div>
              {message && <p className="notice notice--ok">{message}</p>}
              {error && <p className="notice notice--error">{error}</p>}
            </div>
          </SectionCard>

          <SectionCard
            title="Миграция данных"
            description="Ранние версии хранели данные в %APPDATA%/NextCraft. Перенос скопирует файлы в папку data, проверит целостность и сохранит старую папку как резервную копию — исходные файлы не удаляются."
          >
            <div className="settings-list">
              <div className="settings-row">
                <span>Старые данные</span>
                <span className="mono">
                  {legacy === null
                    ? '…'
                    : legacy.exists
                      ? `${legacy.path} — ${legacy.files} файлов, ${(legacy.bytes / 1024 / 1024).toFixed(1)} МБ`
                      : legacy.migrated
                        ? 'уже перенесены'
                        : 'не найдены'}
                </span>
              </div>
              {legacy?.exists && (
                <div className="settings-row">
                  <span />
                  <button
                    type="button"
                    className="button button--primary"
                    onClick={handleMigrate}
                    disabled={migrating}
                  >
                    {migrating ? 'Перенос…' : 'Перенести в папку лаунчера'}
                  </button>
                </div>
              )}
              {migrationResult && (
                <p className="notice notice--ok">
                  Перенесено файлов: {migrationResult.migratedFiles}
                  {migrationResult.skippedExisting > 0 && `, пропущено существующих: ${migrationResult.skippedExisting}`}
                  {migrationResult.conflicts > 0 && `, конфликтов (сохранены новые данные): ${migrationResult.conflicts}`}
                  {' '}. Резервная копия: {migrationResult.backupPath}
                </p>
              )}
            </div>
          </SectionCard>

          <SectionCard title="Резервные копии" description="Резервные копии сборок перед опасными изменениями.">
            <div className="settings-list">
              <label className="settings-row">
                <span>Автобэкап перед удалением</span>
                <input type="checkbox" defaultChecked disabled />
              </label>
              <div className="settings-row">
                <span>Каталог</span>
                <span className="mono muted">data/backups</span>
              </div>
            </div>
          </SectionCard>
        </>
      )}

      {tab === 'diagnostics' && (
        <SectionCard
          title="Диагностика"
          description="System Health Center и логи лаунчера."
        >
          <div className="settings-list">
            <p className="muted">Диагностика и логи сейчас доступны через отдельную страницу. В будущем они будут интегрированы сюда.</p>
          </div>
        </SectionCard>
      )}
    </div>
  );
}
