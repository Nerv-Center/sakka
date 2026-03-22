/** Glass base: semi-transparent, backdrop blur, hard corners */
export const GLASS_CSS = `
  backdrop-filter: blur(20px);
  -webkit-backdrop-filter: blur(20px);
  background: color-mix(in srgb, var(--card-bg, var(--bg)) 80%, transparent);
  border: 1px solid color-mix(in srgb, var(--border) 40%, transparent);
  border-radius: 0;
`
