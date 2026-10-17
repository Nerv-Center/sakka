/** A deliberately narrow authoring subset, not a general-purpose HTML sanitizer.
 * Unknown source remains untouched; only reconstructed inert nodes reach admin previews.
 */
const tags = new Set(['p', 'h2', 'h3', 'h4', 'strong', 'b', 'em', 'i', 'u', 's', 'del', 'blockquote', 'pre', 'code', 'ul', 'ol', 'li', 'br', 'hr', 'table', 'thead', 'tbody', 'tr', 'td', 'th', 'a'])
const discard = new Set(['script', 'style', 'iframe', 'object', 'embed', 'svg', 'math', 'img', 'video', 'audio', 'source', 'link', 'meta', 'template'])

export function safeRichTextLink(value: string): boolean {
  if (!value || [...value].some(char => char.charCodeAt(0) <= 32 || char.charCodeAt(0) === 127 || char === '\\') || value.startsWith('//')) return false
  if (/^(?:\/|\.\.?\/|#)/.test(value)) return true
  try {
    const url = new URL(value)
    return ['http:', 'https:', 'mailto:'].includes(url.protocol) && !url.username && !url.password
  } catch { return false }
}

export function readRichText(source: string): { html: string; preview: string; unsupported: boolean } {
  // A detached template is inert: untrusted resources and event handlers never
  // enter the document. Rebuild the small supported subset with DOM methods.
  const input = document.createElement('template')
  input.innerHTML = source
  let unsupported = source.length > 262144
  const output = document.createElement('div')
  function append(node: Node, parent: Node, depth: number) {
    if (node.nodeType === Node.TEXT_NODE) { parent.appendChild(document.createTextNode(node.textContent ?? '')); return }
    if (!(node instanceof Element)) { unsupported = true; return }
    const tag = node.localName.toLowerCase()
    if (depth > 64 || discard.has(tag)) { unsupported = true; return }
    if (!tags.has(tag)) {
      unsupported = true
      for (const child of node.childNodes) append(child, parent, depth + 1)
      return
    }
    const el = document.createElement(tag)
    for (const attr of node.attributes) {
      const { name, value } = attr
      if (tag === 'a' && name === 'href' && safeRichTextLink(value)) el.setAttribute(name, value)
      else if (tag === 'a' && name === 'target' && ['_blank', '_self'].includes(value)) el.setAttribute(name, value)
      else if (tag === 'a' && name === 'rel' && value.split(/\s+/).every(token => ['noopener', 'noreferrer', 'nofollow'].includes(token))) el.setAttribute(name, value)
      else if (tag === 'a' && name === 'title') el.setAttribute(name, value)
      else if (['td', 'th'].includes(tag) && ['colspan', 'rowspan'].includes(name) && /^[1-9]\d?$/.test(value)) el.setAttribute(name, value)
      else if (tag === 'ol' && name === 'start' && /^\d{1,6}$/.test(value)) el.setAttribute(name, value)
      else unsupported = true
    }
    if (tag === 'a' && el.getAttribute('target') === '_blank') el.setAttribute('rel', 'noopener noreferrer')
    for (const child of node.childNodes) append(child, el, depth + 1)
    parent.appendChild(el)
  }
  for (const child of input.content.childNodes) append(child, output, 0)
  const html = output.innerHTML
  // Preview links are text, not navigation from inside an unsaved editor.
  for (const a of output.querySelectorAll('a')) {
    const span = document.createElement('span')
    span.append(...a.childNodes)
    a.replaceWith(span)
  }
  return { html, preview: output.innerHTML, unsupported }
}
