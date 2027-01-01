import { useEffect, useRef, useState } from 'react';
import { loadImage, loadSkin, onSkinChange } from '../skin';

/** [sx, sy, w, h, dx, dy] on a 16x32 front view. */
type Part = [number, number, number, number, number, number];

const HEAD: Part[] = [
  [8, 8, 8, 8, 4, 0],
  [40, 8, 8, 8, 4, 0],
];
const HEAD_BACK: Part[] = [
  [24, 8, 8, 8, 4, 0],
  [56, 8, 8, 8, 4, 0],
];
const FRONT: Part[] = [
  [20, 20, 8, 12, 4, 8],
  [44, 20, 4, 12, 0, 8],
  [4, 20, 4, 12, 4, 20],
];
const BACK: Part[] = [
  [32, 20, 8, 12, 4, 8],
  [52, 20, 4, 12, 12, 8],
  [12, 20, 4, 12, 8, 20],
];

/** Alex model: the arms are 3 px wide instead of 4. */
const SLIM_FRONT: Part[] = [
  [44, 20, 3, 12, 1, 8],
  [36, 52, 3, 12, 12, 8],
  [44, 36, 3, 12, 1, 8],
  [52, 52, 3, 12, 12, 8],
];
const SLIM_BACK: Part[] = [
  [51, 20, 3, 12, 12, 8],
  [43, 52, 3, 12, 1, 8],
  [51, 36, 3, 12, 12, 8],
  [59, 52, 3, 12, 1, 8],
];

/** Left limbs and the clothing layer exist only in 64x64 skins. */
function bodyParts(back: boolean, modern: boolean, slim = false): Part[] {
  const base = back ? BACK : FRONT;
  if (modern && slim) {
    const [torso, , leg] = base;
    const left: Part[] = back ? [[28, 52, 4, 12, 4, 20]] : [[20, 52, 4, 12, 8, 20]];
    const layer: Part[] = back
      ? [[32, 36, 8, 12, 4, 8], [12, 36, 4, 12, 8, 20], [12, 52, 4, 12, 4, 20]]
      : [[20, 36, 8, 12, 4, 8], [4, 36, 4, 12, 4, 20], [4, 52, 4, 12, 8, 20]];
    return [torso, leg, ...left, ...layer, ...(back ? SLIM_BACK : SLIM_FRONT)];
  }
  if (!modern) {
    const [, arm, leg] = base;
    // Legacy skins reuse the right limbs on the left side.
    return [...base, [arm[0], arm[1], 4, 12, back ? 0 : 12, 8], [leg[0], leg[1], 4, 12, back ? 4 : 8, 20]];
  }
  const left: Part[] = back
    ? [[44, 52, 4, 12, 0, 8], [28, 52, 4, 12, 4, 20]]
    : [[36, 52, 4, 12, 12, 8], [20, 52, 4, 12, 8, 20]];
  const layer: Part[] = back
    ? [[32, 36, 8, 12, 4, 8], [52, 36, 4, 12, 12, 8], [12, 36, 4, 12, 8, 20], [60, 52, 4, 12, 0, 8], [12, 52, 4, 12, 4, 20]]
    : [[20, 36, 8, 12, 4, 8], [44, 36, 4, 12, 0, 8], [4, 36, 4, 12, 4, 20], [52, 52, 4, 12, 12, 8], [4, 52, 4, 12, 8, 20]];
  return [...base, ...left, ...layer];
}

interface CanvasProps {
  skin: string;
  head?: boolean;
  back?: boolean;
  size: number;
  /** Alex model (3 px arms); only meaningful for 64x64 skins. */
  slim?: boolean;
}

export function SkinCanvas({ skin, head, back = false, size, slim = false }: CanvasProps) {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    let alive = true;
    loadImage(skin)
      .then((image) => {
        const context = ref.current?.getContext('2d');
        if (!alive || !context) return;
        context.clearRect(0, 0, 16, 32);
        const face = back ? HEAD_BACK : HEAD;
        const parts = head ? face : [...face, ...bodyParts(back, image.height === 64, slim)];
        for (const [sx, sy, w, h, dx, dy] of parts) {
          context.drawImage(image, sx, sy, w, h, head ? dx - 4 : dx, dy, w, h);
        }
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [skin, head, back, slim]);

  return (
    <canvas
      ref={ref}
      className="skin-canvas"
      width={head ? 8 : 16}
      height={head ? 8 : 32}
      style={{ width: size, height: head ? size : size * 2 }}
    />
  );
}

/** Head of the given user's current skin, kept up to date. */
export default function SkinHead({ userId, size = 36 }: { userId: string; size?: number }) {
  const [skin, setSkin] = useState(() => loadSkin(userId));
  useEffect(() => {
    setSkin(loadSkin(userId));
    return onSkinChange(() => setSkin(loadSkin(userId)));
  }, [userId]);
  return <SkinCanvas skin={skin} head size={size} />;
}
