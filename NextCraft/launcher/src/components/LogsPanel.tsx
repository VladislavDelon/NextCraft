import { useCallback, useEffect, useRef, useState } from 'react';
import * as api from '../api';
import { toastError, toastOk } from './Toast';
import type { LogEntry, LogFileInfo, LogReadResult } from '../types';

const LEVELS = ['', 'DEBUG', 'INFO', 'WARN', 'ERROR', 'FATAL'];
const LEVEL_CLS: Record<string, string> = {
  DEBUG: 'log-entry__level--debug',
  INFO: 'log-entry__level--info',
  WARN: 'log-entry__level--warn',
  ERROR: 'log-entry__level--error',
  FATAL: 'log-entry__level--fatal',
};

function fmtSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export default function LogsPanel() {
  const [files, setFiles] = useState<LogFileInfo[]>([]);
  const [file, setFile] = useState('launcher.log');
  const [level, setLevel] = useState('');
  const [component, setComponent] = useState('');
  const [query, setQuery] = useState('');
  const [result, setResult] = useState<LogReadResult | null>(null);
  const [autoRefresh, setAutoRefresh] = useState(false);
  const timerRef = useRef<number | null>(null);

  const loadFiles = useCallback(() => {
    api.listLogFiles().then(setFiles).catch(() => {});
  }, []);

  const load = useCallback(
    (f = file, lv = level, comp = component, q = query) => {
      api
        .readLauncherLog(f, lv || undefined, comp || undefined, q || undefined, 500)
        .then(setResult)
        .catch((err) => toastError(String(err)));
    },
    [file, level, component, query],
  );

  useEffect(() => {
    loadFiles();
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (autoRefresh) {
      timerRef.current = window.setInterval(() => load(), 3000);
      return () => {
        if (timerRef.current !== null) window.clearInterval(timerRef.current);
      };
    }
    return undefined;
  }, [autoRefresh, load]);

  const copyEntry = async (e: LogEntry) => {
    const text = `${e.ts} ${e.level} ${e.component}: ${e.message}`;
    try {
      await navigator.clipboard.writeText(text);
      toastOk('Запись скопирована');
    } catch {
      toastError('Не удалось скопировать');
    }
  };

  const copyAllErrors = async () => {
    if (!result) return;
    const text = result.entries
      .filter((e) => e.level === 'ERROR' || e.level === 'FATAL' || e.level === 'WARN')
      .map((e) => `${e.ts} ${e.level} ${e.component}: ${e.message}`)
      .join('\n');
    try {
      await navigator.clipboard.writeText(text || '— нет ошибок —');
      toastOk('Ошибки скопированы');
    } catch {
      toastError('Не удалось скопировать');
    }
  };

  const doExport = async () => {
    try {
      const path = await api.exportLauncherLogs();
      toastOk(`Архив создан: ${path}`);
    } catch (err) {
      toastError(String(err));
    }
  };

  const selectedFile = files.find((f) => f.name === file);

  return (
    <div>
      <div className="logs-toolbar">
        <select
          className="select"
          value={file}
          onChange={(e) => {
            setFile(e.target.value);
            setResult(null);
            load(e.target.value);
          }}
        >
          {files.map((f) => (
            <option key={f.name} value={f.name}>
              {f.name} ({fmtSize(f.size)})
            </option>
          ))}
        </select>
        <select className="select" value={level} onChange={(e) => { setLevel(e.target.value); load(file, e.target.value); }}>
          {LEVELS.map((l) => (
            <option key={l} value={l}>{l || 'Все уровни'}</option>
          ))}
        </select>
        <input
          className="input"
          placeholder="Компонент…"
          value={component}
          onChange={(e) => setComponent(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && load()}
          style={{ maxWidth: 160 }}
        />
        <input
          className="input"
          placeholder="Поиск…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && load()}
          style={{ flex: 1, minWidth: 140 }}
        />
        <button type="button" className="button button--ghost button--sm" onClick={() => load()}>
          Обновить
        </button>
        <label className="logs-auto">
          <input
            type="checkbox"
            checked={autoRefresh}
            onChange={(e) => setAutoRefresh(e.target.checked)}
          />
          Авто
        </label>
        <button type="button" className="button button--ghost button--sm" onClick={copyAllErrors}>
          Скопировать ошибки
        </button>
        <button type="button" className="button button--ghost button--sm" onClick={doExport}>
          Экспорт ZIP
        </button>
        <button
          type="button"
          className="button button--ghost button--sm"
          onClick={() => api.openLogsFolder().catch((e) => toastError(String(e)))}
        >
          Папка логов
        </button>
      </div>

      {selectedFile && (
        <p className="muted" style={{ margin: '6px 0 10px', fontSize: '0.875rem' }}>
          {file}: {fmtSize(selectedFile.size)}
          {result ? ` · показано ${result.returned} из ${result.totalLines}` : ''}
          {result?.truncated ? ' · (обрезано)' : ''}
        </p>
      )}

      <div className="log-viewer">
        {!result || result.entries.length === 0 ? (
          <p className="muted" style={{ padding: 16 }}>
            {result ? 'Нет записей по фильтру.' : 'Загрузка…'}
          </p>
        ) : (
          result.entries.map((e, i) => (
            <div key={i} className="log-entry" onClick={() => copyEntry(e)} title="Клик — скопировать">
              <span className="log-entry__ts mono">{e.ts.slice(11, 19) || '—'}</span>
              <span className={`log-entry__level mono ${LEVEL_CLS[e.level] ?? ''}`}>{e.level}</span>
              <span className="log-entry__component mono">{e.component}</span>
              <span className="log-entry__message">{e.message}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
