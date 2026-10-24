(() => {
  const testing = TEST_INTERACTION;
  const rootId = document.currentScript?.dataset.editorRoot;
  const root = rootId ? document.getElementById(rootId) : document;
  document.addEventListener('click', event => {
    const section = event.target.closest?.('[data-page-section]');
    if (!testing) {
      if (event.target.closest?.('a, button[type="submit"]')) event.preventDefault();
      if (event.target.closest?.('button, input, select, textarea, summary, [role="button"], [role="tab"], [contenteditable]')) return;
      if (section && root?.contains(section)) parent.postMessage({type: 'sakka:page-section', id: section.dataset.pageSection}, '*');
    }
  }, true);
  document.addEventListener('submit', event => { if (!testing) event.preventDefault(); }, true);
  // Report the scroll position so the editor can restore it after the next
  // preview load; the editor cannot read this sandboxed document itself.
  let scrollReport = 0;
  window.addEventListener('scroll', () => {
    if (scrollReport) return;
    scrollReport = setTimeout(() => {
      scrollReport = 0;
      parent.postMessage({type: 'sakka:preview-scroll', y: window.scrollY}, '*');
    }, 150);
  }, {passive: true});
  window.addEventListener('message', event => {
    if (event.source !== parent) return;
    if (event.data?.type === 'sakka:restore-scroll') {
      const y = event.data.y;
      if (typeof y === 'number' && Number.isFinite(y)) window.scrollTo(0, y);
      return;
    }
    if (event.data?.type !== 'sakka:select-section') return;
    root?.querySelectorAll('[data-page-section]').forEach(section => {
      section.style.outline = section.dataset.pageSection === event.data.id ? '2px solid var(--accent)' : '';
      section.style.outlineOffset = '6px';
    });
  });
})();
