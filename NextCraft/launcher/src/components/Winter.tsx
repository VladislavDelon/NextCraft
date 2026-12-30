import { useEffect, useRef, useState } from 'react';
import { loadUiPrefs, UI_PREFS_EVENT, type UiPrefs } from '../uiPrefs';

interface Flake {
  x: number;
  y: number;
  size: number;
  flake: boolean;
  speed: number;
  sway: number;
  phase: number;
  alpha: number;
}

/** 5x5 pixel snowflake (an asterisk) drawn with `cell`-pixel cells. */
const sprites = new Map<string, HTMLCanvasElement>();
function flakeSprite(cell: number, color: string): HTMLCanvasElement {
  const key = `${cell}-${color}`;
  let sprite = sprites.get(key);
  if (!sprite) {
    sprite = document.createElement('canvas');
    sprite.width = sprite.height = cell * 5;
    const g = sprite.getContext('2d')!;
    g.fillStyle = color;
    for (let r = 0; r < 5; r++) {
      for (let c = 0; c < 5; c++) {
        if (r === c || r + c === 4 || r === 2 || c === 2) g.fillRect(c * cell, r * cell, cell, cell);
      }
    }
    sprites.set(key, sprite);
  }
  return sprite;
}

function SnowCanvas({ level }: { level: number }) {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) return;
    let width = 0;
    let height = 0;
    let flakes: Flake[] = [];
    let frame = 0;
    let last = 0;

    // Level 1: plain dots. Higher levels: mostly real snowflakes whose cells grow.
    const cell = Math.max(1, level - 1);
    const make = (initial: boolean): Flake => {
      const flake = level > 1 && Math.random() < 0.65;
      const scale = flake ? [Math.max(1, Math.round(cell * 0.6)), cell, cell, cell + (level > 3 ? 1 : 0)][Math.floor(Math.random() * 4)] : 0;
      return {
        x: Math.random() * width,
        y: initial ? Math.random() * height : -24,
        flake,
        size: flake ? scale : [2, 2, 3, 3, 4][Math.floor(Math.random() * 5)],
        speed: 22 + Math.random() * 42,
        sway: 6 + Math.random() * 16,
        phase: Math.random() * Math.PI * 2,
        alpha: 0.5 + Math.random() * 0.45,
      };
    };

    const resize = () => {
      width = canvas.width = window.innerWidth;
      height = canvas.height = window.innerHeight;
      const density = 1 - (level - 1) * 0.14;
      const target = Math.min(170, Math.max(40, Math.round(((width * height) / 12000) * density)));
      while (flakes.length < target) flakes.push(make(true));
      flakes.length = Math.min(flakes.length, target);
    };

    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      const dt = Math.min(0.05, (now - last) / 1000 || 0.016);
      last = now;
      const light = document.documentElement.dataset.theme === 'light';
      ctx.clearRect(0, 0, width, height);
      const color = light ? '#9fbbe0' : '#ffffff';
      ctx.fillStyle = color;
      for (const f of flakes) {
        f.y += f.speed * dt;
        f.phase += dt * 0.9;
        const x = f.x + Math.sin(f.phase) * f.sway;
        if (f.y > height + 30) Object.assign(f, make(false));
        ctx.globalAlpha = f.alpha;
        if (f.flake) ctx.drawImage(flakeSprite(f.size, color), Math.round(x), Math.round(f.y));
        else ctx.fillRect(Math.round(x), Math.round(f.y), f.size, f.size);
      }
      ctx.globalAlpha = 1;
    };

    const onVisibility = () => {
      cancelAnimationFrame(frame);
      if (!document.hidden) {
        last = performance.now();
        frame = requestAnimationFrame(tick);
      }
    };

    resize();
    window.addEventListener('resize', resize);
    document.addEventListener('visibilitychange', onVisibility);
    frame = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener('resize', resize);
      document.removeEventListener('visibilitychange', onVisibility);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [level]);

  return <canvas ref={ref} className="winter-snow" aria-hidden="true" />;
}

/** Winter decor: falling snow, snow drifts at the bottom and a string of
 * lights. Snow caps on cards are plain CSS driven by `data-winter`. */
export default function Winter() {
  const [prefs, setPrefs] = useState<UiPrefs>(loadUiPrefs);

  useEffect(() => {
    const sync = () => setPrefs(loadUiPrefs());
    window.addEventListener(UI_PREFS_EVENT, sync);
    return () => window.removeEventListener(UI_PREFS_EVENT, sync);
  }, []);

  const moving = prefs.snowfall && prefs.motion === 'on' && !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  return (
    <>
      {prefs.winter && (
        <>
          <div className="winter-lights" aria-hidden="true">
            <span />
            <span />
          </div>
          <div className="winter-ground" aria-hidden="true" />
        </>
      )}
      {moving && <SnowCanvas level={Math.min(5, Math.max(1, Math.round(prefs.snowSize)))} />}
    </>
  );
}
