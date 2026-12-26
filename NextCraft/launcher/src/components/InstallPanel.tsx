import { useEffect, useState } from 'react';
import * as api from '../api';
import type { InstallState, Instance, JavaInfo, VerifyReport } from '../types';

interface Props {
  instance: Instance;
  onInstanceUpdated: (instance: Instance) => void;
}

function formatBytes(bytes: number): string {
  if (bytes <= 0) return '0 MB';
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(2)} GB`;
  return `${mb.toFixed(1)} MB`;
}

function percentLabel(state: InstallState): string {
  if (state.percent < 0) return '';
  return `${Math.round(state.percent)}%`;
}

function Progress({ state }: { state: InstallState }) {
  const running = state.status === 'running';
  const width = state.percent >= 0 ? Math.max(0, Math.min(100, state.percent)) : 0;
  return (
    <div className="install-progress">
      <div className="install-progress__bar">
        <div
          className={`install-progress__fill ${running ? 'install-progress__fill--running' : ''}`}
          style={{ width: `${width}%` }}
        />
      </div>
      <div className="install-progress__meta mono">
        <span>{state.stage}</span>
        <span>{state.current}</span>
        <span>
          {state.done}/{state.total}
          {state.percent >= 0 ? ` · ${percentLabel(state)}` : ''}
          {state.bytes_total > 0
            ? ` · ${formatBytes(state.bytes_done)} / ${formatBytes(state.bytes_total)}`
            : state.bytes_done > 0
              ? ` · ${formatBytes(state.bytes_done)}`
              : ''}
        </span>
      </div>
    </div>
  );
}

export default function InstallPanel({ instance, onInstanceUpdated }: Props) {
  const mcVersion = instance.minecraft_version ?? '';
  const isVanilla = instance.loader_type === 'vanilla';
  const isNeoforge = instance.loader_type === 'neoforge';
  const isFabric = instance.loader_type === 'fabric';
  const isLoader = isNeoforge || isFabric;
  const loaderVersion = instance.loader_version ?? '';
  const requiredJava = mcVersion === '1.21.1' ? 21 : null;

  const [javaList, setJavaList] = useState<JavaInfo[]>([]);
  const [javaError, setJavaError] = useState<string | null>(null);
  const [selectedJava, setSelectedJava] = useState('');
  const [javaBusy, setJavaBusy] = useState(false);

  const [mcJob, setMcJob] = useState<InstallState | null>(null);
  const [mcError, setMcError] = useState<string | null>(null);
  const [javaJob, setJavaJob] = useState<InstallState | null>(null);

  const [verifyReport, setVerifyReport] = useState<VerifyReport | null>(null);
  const [verifyError, setVerifyError] = useState<string | null>(null);
  const [verifyBusy, setVerifyBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    api
      .detectJava(mcVersion)
      .then((list) => {
        if (!alive) return;
        setJavaList(list);
        setSelectedJava((prev) => {
          if (prev) return prev;
          return instance.java_settings?.path ?? list.find((item) => item.compatible)?.path ?? '';
        });
      })
      .catch((error) => {
        if (alive) setJavaError(String(error));
      });
    return () => {
      alive = false;
    };
  }, [mcVersion, instance.java_settings?.path]);

  useEffect(() => {
    let alive = true;
    api
      .installStatusForInstance(instance.id)
      .then((state) => {
        if (alive && state && state.status === 'running') {
          setMcJob(state);
        }
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [instance.id]);

  const mcJobId = mcJob?.status === 'running' ? mcJob.job_id : null;
  const javaJobId = javaJob?.status === 'running' ? javaJob.job_id : null;

  useEffect(() => {
    if (!mcJobId && !javaJobId) return;
    const timer = window.setInterval(() => {
      if (mcJobId) {
        api
          .installStatus(mcJobId)
          .then((state) => {
            if (!state) return;
            setMcJob(state);
            if (state.status === 'done') {
              api
                .getInstance(instance.id)
                .then(onInstanceUpdated)
                .catch(() => {});
            }
          })
          .catch(() => {});
      }
      if (javaJobId) {
        api
          .installStatus(javaJobId)
          .then((state) => {
            if (!state) return;
            setJavaJob(state);
            if (state.status === 'done') {
              api.detectJava(mcVersion).then(setJavaList).catch(() => {});
            }
          })
          .catch(() => {});
      }
    }, 1000);
    return () => window.clearInterval(timer);
  }, [mcJobId, javaJobId, instance.id, mcVersion, onInstanceUpdated]);

  const compatibleJava = javaList.filter((item) => item.compatible);
  const hasCompatible = compatibleJava.length > 0;

  const handleInstall = () => {
    setMcError(null);
    const start = isNeoforge
      ? api.startNeoforgeInstall(instance.id)
      : isFabric
        ? api.startFabricInstall(instance.id)
        : api.startMinecraftInstall(instance.id);
    start
      .then((jobId) => api.installStatus(jobId))
      .then((state) => {
        if (state) setMcJob(state);
      })
      .catch((error) => setMcError(String(error)));
  };

  const handleCancelMc = () => {
    if (mcJob) api.cancelInstall(mcJob.job_id).catch(() => {});
  };

  const handleStartJava = () => {
    setJavaError(null);
    api
      .startJavaInstall()
      .then((jobId) => api.installStatus(jobId))
      .then((state) => {
        if (state) setJavaJob(state);
      })
      .catch((error) => setJavaError(String(error)));
  };

  const handleCancelJava = () => {
    if (javaJob) api.cancelInstall(javaJob.job_id).catch(() => {});
  };

  const handleSaveJava = () => {
    setJavaBusy(true);
    setJavaError(null);
    api
      .updateInstanceSettings({
        id: instance.id,
        patch: { java_settings: { path: selectedJava || null } },
      })
      .then((updated) => onInstanceUpdated(updated))
      .catch((error) => setJavaError(String(error)))
      .finally(() => setJavaBusy(false));
  };

  const handleVerify = () => {
    setVerifyBusy(true);
    setVerifyError(null);
    setVerifyReport(null);
    api
      .verifyInstance(instance.id)
      .then(setVerifyReport)
      .catch((error) => setVerifyError(String(error)))
      .finally(() => setVerifyBusy(false));
  };

  const installed = instance.status === 'installed';
  const mcRunning = mcJob?.status === 'running';
  const javaRunning = javaJob?.status === 'running';

  return (
    <div className="settings-list">
      <section className="install-section">
        <h3>
          Установка {isLoader ? `${isNeoforge ? 'NeoForge' : 'Fabric'} ${loaderVersion}` : 'Minecraft'} {mcVersion}
        </h3>
        <p className="muted">
          {isNeoforge
            ? `NeoForge ${loaderVersion} для Minecraft ${mcVersion}. Сначала устанавливается Vanilla-база, затем официальный NeoForge installer загружает библиотеки в libraries и создаёт профиль neoforge-${loaderVersion}.`
            : isFabric
              ? `Fabric Loader ${loaderVersion} для Minecraft ${mcVersion}. Сначала устанавливается Vanilla-база, затем официальный Fabric installer создаёт профиль fabric-loader-${mcVersion}-${loaderVersion}.`
              : `Vanilla ${mcVersion}. Файлы загружаются из официальных источников Mojang в каталоги versions, libraries и assets папки data.`}
        </p>

        {installed ? (
          <div className="notice notice--ok">
            {isLoader
              ? `${isNeoforge ? 'NeoForge' : 'Fabric'} ${loaderVersion} для Minecraft ${mcVersion} установлена и проверена.`
              : `Minecraft ${mcVersion} Vanilla установлена и проверена.`}
          </div>
        ) : isVanilla || isLoader ? (
          <div className="install-actions">
            <button
              type="button"
              className="button button--primary"
              onClick={handleInstall}
              disabled={mcRunning}
            >
              {mcRunning
                ? 'Установка…'
                : isNeoforge
                  ? `Установить NeoForge ${loaderVersion}`
                  : isFabric
                    ? `Установить Fabric ${loaderVersion}`
                    : 'Установить Minecraft'}
            </button>
            {mcJob && mcJob.status !== 'running' && mcJob.status !== 'done' && (
              <span className="muted">
                Последний запуск: {mcJob.status}
                {mcJob.error ? ` — ${mcJob.error}` : ''}
              </span>
            )}
          </div>
        ) : (
          <div className="notice">Установка этого загрузчика появится на следующем этапе.</div>
        )}

        {mcJob && mcJob.status === 'running' && <Progress state={mcJob} />}
        {mcJob && mcJob.status === 'done' && mcJob.result && (
          <p className="notice notice--ok">{mcJob.result}</p>
        )}
        {mcJob && (mcJob.status === 'error' || mcJob.status === 'cancelled') && mcJob.error && (
          <p className="notice notice--error">{mcJob.error}</p>
        )}
        {mcRunning && (
          <button type="button" className="button button--ghost" onClick={handleCancelMc}>
            Отменить установку
          </button>
        )}
        {mcError && <p className="notice notice--error">{mcError}</p>}

        {installed && (
          <div className="install-actions">
            <button
              type="button"
              className="button button--ghost"
              onClick={handleVerify}
              disabled={verifyBusy}
            >
              {verifyBusy ? 'Проверка…' : 'Проверить целостность'}
            </button>
            {verifyReport && (
              <span className={verifyReport.ok ? 'notice notice--ok' : 'notice notice--error'}>
                {verifyReport.ok
                  ? `OK: проверено ${verifyReport.checked} файлов`
                  : `Проблемы: отсутствует ${verifyReport.missing}, повреждено ${verifyReport.corrupt} из ${verifyReport.checked}`}
              </span>
            )}
            {verifyError && <span className="notice notice--error">{verifyError}</span>}
          </div>
        )}
      </section>

      <section className="install-section">
        <h3>Java Runtime</h3>
        <p className="muted">
          Для Minecraft {mcVersion} требуется Java {requiredJava ?? 'подходящей версии'}.
          Системная Java и PATH не изменяются; собственный runtime хранится в data/java.
        </p>
        {javaError && <p className="notice notice--error">{javaError}</p>}
        {javaList.length === 0 && !javaError && <p className="muted">Поиск Java…</p>}
        {javaList.length > 0 && (
          <div className="java-list">
            {javaList.map((item) => (
              <label key={item.path} className={`java-item ${item.compatible ? 'java-item--ok' : ''}`}>
                <input
                  type="radio"
                  name="java-runtime"
                  checked={selectedJava === item.path}
                  onChange={() => setSelectedJava(item.path)}
                />
                <span className="mono">{item.path}</span>
                <span className="muted">
                  {item.version} · spec {item.spec_version}
                  {item.managed ? ' · managed' : ` · ${item.source}`}
                </span>
                <span className={`badge ${item.compatible ? 'badge--ok' : 'badge--warn'}`}>
                  {item.compatible ? 'подходит' : 'не подходит'}
                </span>
              </label>
            ))}
          </div>
        )}
        <div className="install-actions">
          <button
            type="button"
            className="button button--primary"
            onClick={handleSaveJava}
            disabled={javaBusy || !selectedJava}
          >
            {javaBusy ? 'Сохранение…' : 'Сохранить Java для конфигурации'}
          </button>
          {!hasCompatible && (
            <button
              type="button"
              className="button button--ghost"
              onClick={handleStartJava}
              disabled={javaRunning}
            >
              {javaRunning ? 'Загрузка Java…' : 'Установить Java 21'}
            </button>
          )}
        </div>
        {javaJob && javaJob.status === 'running' && <Progress state={javaJob} />}
        {javaJob && javaJob.status === 'done' && javaJob.result && (
          <p className="notice notice--ok">Java runtime: {javaJob.result}</p>
        )}
        {javaJob && (javaJob.status === 'error' || javaJob.status === 'cancelled') && javaJob.error && (
          <p className="notice notice--error">{javaJob.error}</p>
        )}
        {javaRunning && (
          <button type="button" className="button button--ghost" onClick={handleCancelJava}>
            Отменить загрузку Java
          </button>
        )}
      </section>
    </div>
  );
}
