/** Sketch base: hand-drawn borders via SVG clip-path, playful font */
export const SKETCH_CSS = `
  backdrop-filter: blur(30px) saturate(1.4);
  -webkit-backdrop-filter: blur(30px) saturate(1.4);
  background: color-mix(in srgb, var(--card-bg, var(--bg)) 75%, transparent);
  border: none;
  border-radius: 0;
  font-family: 'Yomogi', cursive, system-ui;
`

/** SVG clip-path for wobbly card borders */
export const SKETCH_SVG = `
<svg width="0" height="0" style="position:absolute">
  <defs>
    <clipPath id="sakka-card-sketch" clipPathUnits="objectBoundingBox">
      <path d="M0.02,0.01 C0.15,-0.01 0.35,0.02 0.5,0.005 C0.65,-0.01 0.85,0.02 0.98,0.01
               C1.01,0.15 0.99,0.35 1,0.5 C1.01,0.65 0.98,0.85 0.99,0.99
               C0.85,1.01 0.65,0.98 0.5,1 C0.35,1.01 0.15,0.98 0.01,0.99
               C-0.01,0.85 0.02,0.65 0.005,0.5 C-0.01,0.35 0.02,0.15 0.02,0.01 Z" />
    </clipPath>
  </defs>
</svg>
`

export const SKETCH_CLIP_CSS = `
  clip-path: url(#sakka-card-sketch);
`
