// How a media block's arguments read, with `sakka.typ`'s defaults filled in; shared by the view and the image controls.
import type { MediaDetails, MediaValue } from './types'

type Align = 'left' | 'center' | 'right'
/** What the view draws for a media block, with `sakka.typ`'s defaults filled in. */
export type MediaAttributes = {
  block: number; kind: MediaDetails['kind']; call: MediaDetails['call']; source: string
  alt: string; caption: string | null; align: Align; widthPercent: number | null
}

const aligns: readonly string[] = ['left', 'center', 'right']

export function mediaAttributes(block: number, media: MediaDetails): MediaAttributes {
  return { block, ...readMediaArguments(media) }
}

/** The call, source and shown arguments of a media block, without its block index. */
export function readMediaArguments(media: MediaDetails): Omit<MediaAttributes, 'block'> {
  const value = (name: string): MediaValue | undefined => media.arguments.find(argument => argument.name === name)?.value
  const alt = value('alt'), caption = value('caption'), align = value('align'), width = value('width')
  return { kind: media.kind, call: media.call, source: media.source.value,
    alt: alt?.kind === 'string' ? alt.value : '',
    caption: caption?.kind === 'string' ? caption.value : caption?.kind === 'content' ? caption.text : null,
    // `sakka.typ` also takes the alignment as a string.
    align: (align?.kind === 'align' || align?.kind === 'string') && aligns.includes(align.value) ? align.value as Align : 'left',
    // Lengths, strings and `auto` show at the full column; a ratio shows at its percent.
    widthPercent: width?.kind === 'ratio' ? Math.min(100, Math.max(1, width.percent)) : null }
}
