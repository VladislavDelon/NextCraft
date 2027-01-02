import { useEffect, useRef, useState } from 'react';
import { SkinViewer, WalkingAnimation } from 'skinview3d';

interface Props {
  /** Data/remote URL of the 64×64 skin texture. */
  skin: string;
  /** URL of the cape texture; omit/empty to show none. */
  cape?: string | null;
  slim: boolean;
  width?: number;
  height?: number;
}

/** Interactive 3D preview of the player model: drag to rotate, wheel to zoom.
 *  Used on the account page so skins and capes can be inspected properly. */
export default function Skin3D({ skin, cape, slim, width = 150, height = 190 }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const viewerRef = useRef<SkinViewer | null>(null);
  const [walking, setWalking] = useState(false);

  useEffect(() => {
    const viewer = new SkinViewer({
      canvas: canvasRef.current as HTMLCanvasElement,
      width,
      height,
    });
    viewer.autoRotate = true;
    viewer.autoRotateSpeed = 0.5;
    viewer.controls.enablePan = false;
    viewer.controls.enableZoom = true;
    viewer.controls.minDistance = 30;
    viewer.controls.maxDistance = 80;
    viewerRef.current = viewer;
    return () => {
      viewer.dispose();
      viewerRef.current = null;
    };
  }, [width, height]);

  useEffect(() => {
    const viewer = viewerRef.current;
    if (!viewer || !skin) return;
    void viewer.loadSkin(skin, { model: slim ? 'slim' : 'default' });
  }, [skin, slim]);

  useEffect(() => {
    const viewer = viewerRef.current;
    if (!viewer) return;
    if (cape) {
      void viewer.loadCape(cape);
    } else {
      viewer.resetCape();
    }
  }, [cape]);

  useEffect(() => {
    const viewer = viewerRef.current;
    if (!viewer) return;
    viewer.animation = walking ? new WalkingAnimation() : null;
  }, [walking]);

  return (
    <div className="skin3d-wrap">
      <canvas ref={canvasRef} className="skin3d" title="Потяни мышкой, чтобы повернуть" />
      <button
        type="button"
        className={`button button--sm ${walking ? 'button--success' : 'button--ghost'}`}
        onClick={() => setWalking((w) => !w)}
      >
        Ходьба
      </button>
    </div>
  );
}
