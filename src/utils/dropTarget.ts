// Pure helpers for Drop / Throw hit-testing (unit-tested with plain Node).

export interface PhysicalPoint {
  x: number;
  y: number;
}

/** Tauri reports drag positions in physical pixels; DOM hit-testing needs CSS pixels. */
export function toCssPoint(p: PhysicalPoint, devicePixelRatio: number): PhysicalPoint {
  const dpr = devicePixelRatio > 0 ? devicePixelRatio : 1;
  return { x: p.x / dpr, y: p.y / dpr };
}

export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export function pointInRect(p: PhysicalPoint, r: Rect): boolean {
  return p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom;
}

/** Id of the first target rectangle containing the point, or null. */
export function targetAt(p: PhysicalPoint, targets: { id: string; rect: Rect }[]): string | null {
  for (const t of targets) {
    if (pointInRect(p, t.rect)) return t.id;
  }
  return null;
}
