import { useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import Modal from './Modal';
import { toastError, toastOk } from './Toast';
import { createInstanceFromModpack, importIntoInstance, importModpack } from '../api';
import type { Instance } from '../types';

interface Props {
  instances: Instance[];
  activeId: string | null;
  onClose: () => void;
  onImported: () => void;
}

type Kind = 'world' | 'pack';

const HELP: Record<Kind, { title: string; steps: string[] }> = {
  world: {
    title: 'Как перенести мир',
    steps: [
      'Откройте папку с игрой: Win+R, введите %appdata%\\.minecraft\\saves и нажмите Enter.',
      'Найдите папку мира. Внутри неё должен лежать файл level.dat.',
      'Нажмите ниже «Выбрать папку мира» и укажите эту папку. Можно выбрать и zip-архив с миром.',
      'Мир появится в выбранной сборке. Для ванильного мира выбирайте ванильную сборку той же версии Minecraft.',
      'Мир с модами работает только в сборке с теми же модами: сначала перенесите сборку.',
    ],
  },
  pack: {
    title: 'Как перенести сборку с модами',
    steps: [
      'Сначала создайте в «Мои миры» новую конфигурацию с той же версией Minecraft и загрузчиком (NeoForge или Fabric), что у сборки.',
      'Найдите папку сборки: в ней лежат папки mods и config (у других лаунчеров это папка экземпляра или .minecraft).',
      'Нажмите «Выбрать папку сборки» или выберите zip-архив с этой папкой.',
      'Переносятся mods, config, defaultconfigs, kubejs, scripts, resourcepacks, shaderpacks, saves, options.txt и servers.dat. Файлы с тем же именем заменяются.',
      'Сборка Modrinth (файл .mrpack) импортируется отдельной кнопкой: лаунчер сам создаст конфигурацию и скачает моды.',
    ],
  },
};

export default function ImportModal({ instances, activeId, onClose, onImported }: Props) {
  const targets = instances.filter((i) => i.game_type === 'minecraft_original');
  const [kind, setKind] = useState<Kind>('world');
  const [target, setTarget] = useState(targets.find((i) => i.id === activeId)?.id ?? targets[0]?.id ?? '');
  const [busy, setBusy] = useState(false);

  const run = async (task: () => Promise<string | null>) => {
    setBusy(true);
    try {
      const done = await task();
      if (done) {
        toastOk(done);
        onImported();
        onClose();
      }
    } catch (err) {
      toastError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const pick = (directory: boolean) =>
    run(async () => {
      const path = await openDialog(
        directory ? { directory: true, multiple: false } : { multiple: false, filters: [{ name: 'Архив', extensions: ['zip'] }] },
      );
      if (typeof path !== 'string') return null;
      const report = await importIntoInstance(target, path, kind);
      return kind === 'world' ? `Мир «${report.name}» добавлен` : `Сборка перенесена: ${report.files} файлов`;
    });

  const pickMrpack = () =>
    run(async () => {
      const path = await openDialog({ multiple: false, filters: [{ name: 'Сборка Modrinth', extensions: ['mrpack'] }] });
      if (typeof path !== 'string') return null;
      const pack = await importModpack(path);
      await createInstanceFromModpack(pack.id, pack.name);
      return `Конфигурация «${pack.name}» создана`;
    });

  const noun = kind === 'world' ? 'мира' : 'сборки';
  return (
    <Modal title="Импорт" onClose={onClose}>
      <div className="chips">
        {(['world', 'pack'] as const).map((k) => (
          <button key={k} type="button" className={`button button--sm ${kind === k ? 'button--success' : 'button--ghost'}`} onClick={() => setKind(k)}>
            {k === 'world' ? 'Мир' : 'Сборка'}
          </button>
        ))}
      </div>

      <div className="notice">
        <strong>{HELP[kind].title}</strong>
        <ol className="import-steps">
          {HELP[kind].steps.map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ol>
      </div>

      <div className="field">
        <label htmlFor="import-target">В какую конфигурацию</label>
        <select id="import-target" className="select" value={target} onChange={(e) => setTarget(e.target.value)}>
          {targets.length === 0 && <option value="">Нет конфигураций</option>}
          {targets.map((i) => (
            <option key={i.id} value={i.id}>
              {i.name} (MC {i.minecraft_version ?? '?'})
            </option>
          ))}
        </select>
      </div>

      <div className="form__footer">
        {kind === 'pack' && (
          <button type="button" className="button button--ghost" disabled={busy} onClick={pickMrpack}>
            Импорт .mrpack
          </button>
        )}
        <button type="button" className="button button--ghost" disabled={busy || !target} onClick={() => pick(false)}>
          Выбрать zip
        </button>
        <button type="button" className="button button--primary" disabled={busy || !target} onClick={() => pick(true)}>
          {busy ? 'Копируем…' : `Выбрать папку ${noun}`}
        </button>
      </div>
    </Modal>
  );
}
