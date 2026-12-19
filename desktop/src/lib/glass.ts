// Coordinates run from the shortcut towards the far edge. Mirror for a left-hand panel.
export function panelOutline(width: number, height: number, join: number, progress: number, padding = 0) {
  join += padding;
  const r = 21;
  const p = Math.min(1, progress);
  // Clear the neighbouring shortcut before the panel gets tall enough to touch it.
  const near = r + 30 * (1 - (1 - p) ** 6);
  const far = 2 * r + (width + 30 - r) * progress;
  // Let the leading edge travel first, then unfurl vertically on either side of the icon.
  const spread = progress * (0.55 + 0.45 * p);
  const top = join - r - (join - padding - r) * spread;
  const bottom = join + r + (height + padding - join - r) * spread;
  const radius = Math.min(24 + 16 * (1 - p), (bottom - top) / 2, (far - near) / (1 + p));
  const upper = Math.min(16 * p, (join - r - top) / 2);
  const lower = Math.min(16 * p, (bottom - join - r) / 2);
  const a = Math.min(radius * p, join - r - top - upper);
  const b = Math.min(radius * p, bottom - join - r - lower);

  return [
    "M", r, join - r,
    "C", r + 18 * p, join - r, near, join - r, near, join - r - upper,
    "V", top + a, "Q", near, top, near + a, top,
    "H", far - radius, "A", radius, radius, 0, 0, 1, far, top + radius,
    "V", bottom - radius, "A", radius, radius, 0, 0, 1, far - radius, bottom,
    "H", near + b, "Q", near, bottom, near, bottom - b,
    "V", join + r + lower,
    "C", near, join + r, r + 18 * p, join + r, r, join + r,
    "A", r, r, 0, 0, 1, r, join - r, "Z",
  ].join(" ");
}
