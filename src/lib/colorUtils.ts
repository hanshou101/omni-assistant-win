import type { ScreenRect, SnapCandidateRect } from "../types/protocol";

export interface UiColorSample {
  hex: string;
  rgb: [number, number, number];
  rgbCss: string;
  hslCss: string;
  contrastHex: string;
}

export function formatRgbHex(r: number, g: number, b: number): string {
  const toHex = (n: number) => Math.max(0, Math.min(255, Math.round(n))).toString(16).padStart(2, "0").toUpperCase();
  return `#${toHex(r)}${toHex(g)}${toHex(b)}`;
}

export function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rf = r / 255;
  const gf = g / 255;
  const bf = b / 255;
  const max = Math.max(rf, gf, bf);
  const min = Math.min(rf, gf, bf);
  const delta = max - min;
  const l = (max + min) / 2;
  const s = delta === 0 ? 0 : delta / (1 - Math.abs(2 * l - 1));
  let h = 0;
  if (delta !== 0) {
    if (max === rf) {
      h = 60 * (((gf - bf) / delta) % 6);
    } else if (max === gf) {
      h = 60 * ((bf - rf) / delta + 2);
    } else {
      h = 60 * ((rf - gf) / delta + 4);
    }
  }
  if (h < 0) h += 360;
  return [Math.round(h) % 360, Math.round(s * 100), Math.round(l * 100)];
}

export function sampleFromRgb(r: number, g: number, b: number): UiColorSample {
  const hex = formatRgbHex(r, g, b);
  const [h, s, l] = rgbToHsl(r, g, b);
  const yiq = (r * 299 + g * 587 + b * 114) / 1000;
  return {
    hex,
    rgb: [r, g, b],
    rgbCss: `rgb(${r}, ${g}, ${b})`,
    hslCss: `hsl(${h}, ${s}%, ${l}%)`,
    contrastHex: yiq >= 145 ? "#0F172A" : "#F8FAFC",
  };
}

export function hitTestSnapCandidate(
  virtualX: number,
  virtualY: number,
  uiaRects: SnapCandidateRect[],
  windowRects: SnapCandidateRect[],
): SnapCandidateRect | null {
  const contains = (r: ScreenRect) =>
    r.width > 0 &&
    r.height > 0 &&
    virtualX >= r.x &&
    virtualX < r.x + r.width &&
    virtualY >= r.y &&
    virtualY < r.y + r.height;

  let bestUia: SnapCandidateRect | null = null;
  let bestArea = Number.POSITIVE_INFINITY;
  for (const c of uiaRects) {
    if (c.rect.width < 8 || c.rect.height < 8) continue;
    if (!contains(c.rect)) continue;
    const area = c.rect.width * c.rect.height;
    if (area < bestArea) {
      bestArea = area;
      bestUia = c;
    }
  }
  if (bestUia) return bestUia;

  for (const w of windowRects) {
    if (w.rect.width >= 16 && w.rect.height >= 16 && contains(w.rect)) {
      return w;
    }
  }
  return null;
}

export function normalizeRectFromPoints(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
): ScreenRect {
  const left = Math.min(x1, x2);
  const top = Math.min(y1, y2);
  const width = Math.max(1, Math.abs(x2 - x1));
  const height = Math.max(1, Math.abs(y2 - y1));
  return { x: left, y: top, width, height };
}
