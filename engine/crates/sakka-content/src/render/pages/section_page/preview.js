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
  window.addEventListener('message', event => {
    if (event.source !== parent || event.data?.type !== 'sakka:select-section') return;
    root?.querySelectorAll('[data-page-section]').forEach(section => {
      section.style.outline = section.dataset.pageSection === event.data.id ? '2px solid var(--accent)' : '';
      section.style.outlineOffset = '6px';
    });
  });
})();
