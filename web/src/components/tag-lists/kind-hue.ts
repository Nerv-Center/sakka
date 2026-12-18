import { KIND_HUES, type KindHue } from '@/utils/kind-colours'

/** A kind hue as given, or grey for anything that is not one of the eight; the one check behind every kind colour. */
export function checkedKindHue(hue: string): KindHue {
  return (KIND_HUES as readonly string[]).includes(hue) ? hue as KindHue : 'grey'
}
