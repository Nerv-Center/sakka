/** Text nodes and the attributes a reader sees or hears; icons and glyphs marked aria-hidden are skipped. */
export function visibleStrings(root: Element): string[] {
  const found: string[] = []
  const walk = (node: Node) => {
    if (node instanceof Element) {
      if (node.getAttribute('aria-hidden') === 'true') return
      for (const name of ['aria-label', 'title', 'placeholder']) found.push(node.getAttribute(name) ?? '')
    } else if (node.nodeType === Node.TEXT_NODE) found.push(node.textContent ?? '')
    node.childNodes.forEach(walk)
  }
  walk(root)
  return found.map(value => value.trim()).filter(Boolean)
}
