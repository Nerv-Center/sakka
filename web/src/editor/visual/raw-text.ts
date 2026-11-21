// UTF-8 helpers for raw body offsets, which count bytes.
const encoder = new TextEncoder()

/** The body's UTF-8 bytes, which raw offsets index. */
export const rawBytes = (text: string): Uint8Array => encoder.encode(text)
/** The length of `text` in UTF-8 bytes. */
export const byteSize = (text: string): number => encoder.encode(text).length
/** A space, tab or line break byte. */
export const isBlankByte = (byte: number | undefined): boolean => byte === 32 || byte === 9 || byte === 10 || byte === 13
