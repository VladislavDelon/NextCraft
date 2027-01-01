import { playerSkin, setPlayerSkin } from './api';

/** Local skin storage. The skin is shown in the launcher only for now. */
const DEFAULT_SKIN = '/art/skin-miner.png';

const key = (userId: string) => `nextcraft.skin.${userId}`;
const listeners = new Set<() => void>();

export function loadSkin(userId: string): string {
  return localStorage.getItem(key(userId)) ?? DEFAULT_SKIN;
}

/** Converts any skin to a 64x64 PNG data URL, the format the game expects. */
async function toModernPng(url: string): Promise<string> {
  const image = await loadImage(url);
  const canvas = document.createElement('canvas');
  canvas.width = 64;
  canvas.height = 64;
  const context = canvas.getContext('2d');
  if (!context) throw new Error('canvas недоступен');
  context.drawImage(image, 0, 0);
  if (image.height === 32) {
    // Old skins have no left limbs: reuse the right ones.
    context.drawImage(image, 0, 16, 16, 16, 16, 48, 16, 16);
    context.drawImage(image, 40, 16, 16, 16, 32, 48, 16, 16);
  }
  return canvas.toDataURL('image/png');
}

/** Hands the saved skin to the backend so the game can use it. */
export async function syncSkin(userId: string): Promise<void> {
  const saved = localStorage.getItem(key(userId));
  if (!saved) return;
  const data = atob((await toModernPng(saved)).split(',')[1]);
  await setPlayerSkin(Array.from(data, (c) => c.charCodeAt(0)));
}

/** Stores a skin PNG (bytes) as the user's skin — used for server-side updates. */
export function adoptSkin(userId: string, png: number[]): void {
  let binary = '';
  for (const byte of png) binary += String.fromCharCode(byte);
  saveSkin(userId, `data:image/png;base64,${btoa(binary)}`);
}

/** Adopts the skin pulled from the account service when there is none locally. */
export async function pullSkin(userId: string): Promise<void> {
  if (localStorage.getItem(key(userId))) return;
  const png = await playerSkin();
  if (png?.length) adoptSkin(userId, png);
}

export function saveSkin(userId: string, skin: string): void {
  localStorage.setItem(key(userId), skin);
  listeners.forEach((listener) => listener());
}

export function onSkinChange(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Reads an image file as a data URL. */
export function readDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error('не удалось прочитать файл'));
    reader.readAsDataURL(file);
  });
}

export function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    // Remote skins are read back from a canvas to filter the catalog.
    image.crossOrigin = 'anonymous';
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error('файл не является картинкой'));
    image.src = src;
  });
}

/** False for head-only textures, which have no painted torso. */
export async function hasBody(url: string): Promise<boolean> {
  const canvas = document.createElement('canvas');
  canvas.width = 8;
  canvas.height = 12;
  const context = canvas.getContext('2d');
  if (!context) return true;
  context.drawImage(await loadImage(url), 20, 20, 8, 12, 0, 0, 8, 12);
  const pixels = context.getImageData(0, 0, 8, 12).data;
  return pixels.filter((value, i) => i % 4 === 3 && value > 0).length > 80;
}
