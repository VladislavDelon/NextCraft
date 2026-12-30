import { useEffect, useState } from 'react';
import SectionCard from './SectionCard';
import { toastError, toastOk } from './Toast';
import { getUserSettings, setUserSettings } from '../api';

const JVM_PRESETS = [
  { label: 'Стандартные', value: '' },
  {
    label: 'Меньше фризов (G1GC)',
    value: '-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:MaxGCPauseMillis=50 -XX:G1NewSizePercent=20',
  },
  { label: 'ZGC (от 8 ГБ памяти)', value: '-XX:+UseZGC' },
];

const SIZES = ['854x480', '1280x720', '1600x900', '1920x1080'];

/** Options added to every Minecraft launch of the current user. */
export default function LaunchSettings() {
  const [jvmArgs, setJvmArgs] = useState('');
  const [size, setSize] = useState('');
  const [fullscreen, setFullscreen] = useState(false);

  useEffect(() => {
    getUserSettings()
      .then((s) => {
        setJvmArgs(typeof s.jvmArgs === 'string' ? s.jvmArgs : '');
        setSize(s.windowWidth && s.windowHeight ? `${s.windowWidth}x${s.windowHeight}` : '');
        setFullscreen(s.fullscreen === true);
      })
      .catch((err) => toastError(String(err)));
  }, []);

  const save = async () => {
    const [windowWidth, windowHeight] = size ? size.split('x').map(Number) : [null, null];
    try {
      const current = await getUserSettings();
      await setUserSettings({ ...current, jvmArgs: jvmArgs.trim(), windowWidth, windowHeight, fullscreen });
      toastOk('Параметры запуска сохранены');
    } catch (err) {
      toastError(String(err));
    }
  };

  return (
    <SectionCard title="Запуск игры" description="Применяется к следующему запуску любой конфигурации Minecraft.">
      <div className="settings-list">
        <label className="settings-row">
          <span>Окно игры</span>
          <select className="select select--sm" value={size} onChange={(e) => setSize(e.target.value)}>
            <option value="">По умолчанию</option>
            {SIZES.map((s) => (
              <option key={s} value={s}>
                {s.replace('x', ' × ')}
              </option>
            ))}
          </select>
        </label>
        <label className="settings-row">
          <span>Полный экран</span>
          <input type="checkbox" className="switch" checked={fullscreen} onChange={(e) => setFullscreen(e.target.checked)} />
        </label>
        <label className="settings-row">
          <span>Набор параметров Java</span>
          <select
            className="select select--sm"
            value={JVM_PRESETS.some((p) => p.value === jvmArgs) ? jvmArgs : 'custom'}
            onChange={(e) => e.target.value !== 'custom' && setJvmArgs(e.target.value)}
          >
            {JVM_PRESETS.map((p) => (
              <option key={p.label} value={p.value}>
                {p.label}
              </option>
            ))}
            <option value="custom">Свои</option>
          </select>
        </label>
        <div className="field">
          <label htmlFor="jvm-args">Аргументы JVM (через пробел, начинаются с «-»)</label>
          <input id="jvm-args" className="input mono" value={jvmArgs} onChange={(e) => setJvmArgs(e.target.value)} />
        </div>
        <div className="form__footer">
          <button type="button" className="button button--primary" onClick={save}>
            Сохранить
          </button>
        </div>
      </div>
    </SectionCard>
  );
}
