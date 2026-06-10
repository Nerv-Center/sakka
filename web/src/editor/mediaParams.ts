/**
 * Parsed parameters of a #media() call.
 */
export interface MediaParams {
  filename: string
  width?: string    // e.g. "100%", "60%", "300pt"
  height?: string   // e.g. "auto", "200pt"
  fit?: string      // "cover", "contain", "stretch"
  scaling?: string  // "smooth", "pixelated"
  align?: string    // "left", "center", "right"
  alt?: string
  caption?: string
}

/**
 * Parse a #media() call from a source line.
 * Returns null if the line doesn't contain a #media() call.
 */
export function parseMediaCall(line: string): MediaParams | null {
  // Match #media("filename" followed by optional params and closing )
  const match = line.match(/#media\(\s*"([^"]+)"(.*)\)/)
  if (!match) return null

  const filename = match[1]!
  const rest = match[2]!

  const params: MediaParams = { filename }

  // Parse named parameters: key: value
  const paramRe = /(\w[\w-]*)\s*:\s*(?:"([^"]*)"|(\S+?))\s*(?:,|$)/g
  let pm: RegExpExecArray | null
  while ((pm = paramRe.exec(rest)) !== null) {
    const key = pm[1]!
    const value = pm[2] ?? pm[3]!
    switch (key) {
      case 'width': params.width = value; break
      case 'height': params.height = value; break
      case 'fit': params.fit = value; break
      case 'scaling': params.scaling = value; break
      case 'align': params.align = value; break
      case 'alt': params.alt = value; break
      case 'caption': params.caption = value; break
    }
  }

  return params
}

/**
 * Build a #media() call string from parameters.
 * Only includes non-default parameters.
 */
export function buildMediaCall(params: MediaParams): string {
  const args: string[] = [`"${params.filename}"`]

  if (params.align && params.align !== 'left') {
    // Native Typst alignment value (not a string)
    args.push(`align: ${params.align}`)
  }
  if (params.width && params.width !== '100%') {
    args.push(`width: ${params.width}`)
  }
  if (params.height && params.height !== 'auto') {
    args.push(`height: ${params.height}`)
  }
  if (params.fit && params.fit !== 'cover') {
    args.push(`fit: "${params.fit}"`)
  }
  if (params.scaling && params.scaling !== 'smooth') {
    args.push(`scaling: "${params.scaling}"`)
  }
  if (params.alt) {
    args.push(`alt: "${params.alt}"`)
  }

  return `#media(${args.join(', ')})`
}

/**
 * Replace the #media() call on a source line with updated parameters.
 */
export function replaceMediaOnLine(line: string, params: MediaParams): string {
  const indent = line.match(/^(\s*)/)?.[1] ?? ''
  return indent + buildMediaCall(params)
}
