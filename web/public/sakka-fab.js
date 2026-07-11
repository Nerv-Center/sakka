// web/public/sakka-fab.js
//
// Public-site Floating Action Button for logged-in users.
//
// Injects a small "+ New post" FAB in the bottom-LEFT corner (clear of the
// reader/admin bar, which owns the bottom-right) that links to the kanri home,
// where the "New Post" action opens the space/category picker modal.
// Visible only when:
//   - GET /api/auth/me confirms author+ role
//   - The user's `editor_fab_visible` preference is not "false"
//
// Right-clicking the FAB triggers a hide-this-button shortcut that flips
// the preference inline.
/* global fetch, document, confirm, alert */
(function () {
  'use strict'

  const ROLE_RANK = { viewer: 0, author: 1, editor: 2, moderator: 3, admin: 4 }

  async function main() {
    let me
    try {
      const res = await fetch('/api/auth/me', { credentials: 'include' })
      if (!res.ok) return
      me = await res.json()
    } catch {
      return // not logged in, network error, etc.
    }

    if (!me || (ROLE_RANK[me.role] ?? -1) < ROLE_RANK.author) return

    let prefVisible = true
    try {
      const pr = await fetch('/api/user/preferences', { credentials: 'include' })
      if (pr.ok) {
        const data = await pr.json()
        prefVisible = data.preferences?.editor_fab_visible !== 'false'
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

    // Right-click -> hide this button (flips the preference)
    link.addEventListener('contextmenu', async (e) => {
      e.preventDefault()
      if (!confirm('Hide this "New post" button? You can re-enable it in your profile preferences.')) return
      try {
        await fetch('/api/user/preferences', {
          method: 'PUT',
          credentials: 'include',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ preferences: { editor_fab_visible: 'false' } }),
        })
        link.remove()
      } catch {
        alert('Failed to save preference. Try again in a moment.')
      }
    })

    document.body.appendChild(link)
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', main)
  } else {
    main()
  }
})()
