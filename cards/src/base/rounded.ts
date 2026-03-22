/** Rounded base: semi-transparent, backdrop blur, rounded corners, shadow */
export const ROUNDED_CSS = `
  backdrop-filter: blur(20px) saturate(1.3);
  -webkit-backdrop-filter: blur(20px) saturate(1.3);
  background: color-mix(in srgb, var(--card-bg, var(--bg)) 80%, transparent);
  border: 1px solid color-mix(in srgb, var(--border) 30%, transparent);
  border-radius: 16px;
  box-shadow: 0 8px 40px rgba(0,0,0,0.15);
`
