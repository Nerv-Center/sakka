// web/public/sakka-fab.js
//
// Public-site Floating Action Button for logged-in users.
//
// Injects a small "+ New post" FAB in the bottom-LEFT corner (clear of the
// reader/admin bar, which owns the bottom-right) that links to the kanri home,
// where the "New Post" action opens the space/category picker modal.
// Visible only when:
//   - GET /api/auth/me confirms an admin account. The response carries the
//     account role but not per-space write access, so other accounts do not
//     get the button.
//   - The `editor_fab_visible` user setting (GET /api/settings/user) is not
//     false
//
// Right-clicking the FAB hides it: the setting is saved with
// PATCH /api/settings/user, and the button is removed only after that
// succeeds.
/* global fetch, document, confirm, alert */
(function () {
  'use strict'

  async function main() {
    let me
    try {
      const res = await fetch('/api/auth/me', { credentials: 'include' })
      if (!res.ok) return
      me = await res.json()
    } catch {
      return // not logged in, network error, etc.
    }

    if (!me || me.role !== 'admin') return

    let prefVisible = true
    try {
      const res = await fetch('/api/settings/user', { credentials: 'include' })
      if (res.ok) {
        const data = await res.json()
        // A saved boolean comes back as a JSON boolean; compare as text so the
        // string form is also hidden.
        prefVisible = String(data.values?.editor_fab_visible) !== 'false'
      }
    } catch {
      // fail open — show by default
    }

    if (!prefVisible) return

    injectFab()
  }

  function injectFab() {
    const link = document.createElement('a')
    link.href = '/_kanri/'
    link.title = 'Write a new post'
    link.setAttribute('aria-label', 'Write a new post')
    link.style.cssText = [
      'position:fixed',
      'bottom:1.5rem',
      'left:1.5rem',
      'width:3.25rem',
      'height:3.25rem',
      'border-radius:9999px',
      'background:#6366f1',
      'color:#fff',
      'box-shadow:0 4px 16px rgba(99,102,241,0.35)',
      'display:flex',
      'align-items:center',
      'justify-content:center',
      'font-size:1.5rem',
      'text-decoration:none',
      'z-index:9999',
      'transition:transform 0.15s ease, box-shadow 0.15s ease',
      'cursor:pointer',
    ].join(';')
    link.innerHTML = '+'

    link.addEventListener('mouseenter', () => {
      link.style.transform = 'scale(1.05)'
      link.style.boxShadow = '0 6px 22px rgba(99,102,241,0.5)'
    })
    link.addEventListener('mouseleave', () => {
      link.style.transform = ''
      link.style.boxShadow = '0 4px 16px rgba(99,102,241,0.35)'
    })

    // Right-click -> hide this button (flips the setting)
    link.addEventListener('contextmenu', async (e) => {
      e.preventDefault()
      if (!confirm('Hide this "New post" button? You can re-enable it in your profile preferences.')) return
      let saved = false
      try {
        const res = await fetch('/api/settings/user', {
          method: 'PATCH',
          credentials: 'include',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ editor_fab_visible: 'false' }),
        })
        saved = res.ok
      } catch {
        // network error: the setting was not saved
      }
      if (saved) link.remove()
      else alert('Failed to save preference. Try again in a moment.')
    })

    document.body.appendChild(link)
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', main)
  } else {
    main()
  }
})()
