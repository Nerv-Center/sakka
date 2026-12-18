import { checkedKindHue } from '@/components/tag-lists/kind-hue'

/** The `--kl` variable the `kind-dot` shortcut reads. */
export function kindDotStyle(hue: string): Record<string, string> {
  return { '--kl': `var(--kind-${checkedKindHue(hue)}-line)` }
}
