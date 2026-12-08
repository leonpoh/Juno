// biome-ignore-all lint: Juno's spotlight, passed to Runtime.callFunctionOn / evaluated in the isolated world.
// Points at the exact control an inbox item is about: scrolls it into view, dims the rest of the
// page, rings the control and shows a short hint next to it ("Tick the box", "Approve in Juno").
// It only draws: it never clicks or types, and it goes away on its own after a while, on Escape,
// or when the person clicks anywhere. `this` is the control when Juno knows its node; otherwise it
// is found by CSS selector, then by role and accessible name.
function (hint, css, role, name) {
  const KEY = Symbol.for('juno.spotlight')
  const old = window[KEY]
  if (old) old.remove()

  const byName = () => {
    if (!name) return null
    const wanted = name.trim().toLowerCase()
    const pool = role === 'link' ? 'a[href],[role=link]'
      : role === 'checkbox' ? 'input[type=checkbox],[role=checkbox]'
      : role === 'textbox' ? 'input,textarea,[contenteditable=true],[role=textbox]'
      : 'button,input[type=submit],input[type=button],a[href],[role=button]'
    const label = (el) => (el.getAttribute('aria-label') || el.innerText || el.value || el.title || '').trim().toLowerCase()
    const all = [...document.querySelectorAll(pool)]
    return all.find((el) => label(el) === wanted) || all.find((el) => label(el).includes(wanted)) || null
  }
  let el = this && this.nodeType === 1 ? this : null
  if (!el && css) el = document.querySelector(css)
  if (!el) el = byName()
  if (!el) return { shown: false }

  el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' })
  const host = document.createElement('juno-spotlight')
  host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483647;pointer-events:none'
  const root = host.attachShadow({ mode: 'closed' })
  root.innerHTML = `<style>
    .ring{position:fixed;border:3px solid #6d5efc;border-radius:8px;box-shadow:0 0 0 9999px rgba(15,15,30,.45),0 0 0 6px rgba(109,94,252,.35);transition:all .2s;animation:pulse 1.4s ease-in-out infinite}
    @keyframes pulse{50%{box-shadow:0 0 0 9999px rgba(15,15,30,.45),0 0 0 12px rgba(109,94,252,.15)}}
    .tip{position:fixed;max-width:280px;background:#1b1838;color:#fff;font:600 13px/1.35 system-ui,sans-serif;padding:8px 12px;border-radius:8px;box-shadow:0 6px 20px rgba(0,0,0,.3)}
    .tip b{color:#b9b2ff;font-weight:700;margin-right:6px}
  </style><div class="ring"></div><div class="tip"><b>Juno</b><span></span></div>`
  root.querySelector('span').textContent = hint || 'Here'
  const ring = root.querySelector('.ring')
  const tip = root.querySelector('.tip')
  const place = () => {
    const r = el.getBoundingClientRect()
    Object.assign(ring.style, { left: `${r.left - 6}px`, top: `${r.top - 6}px`, width: `${r.width + 12}px`, height: `${r.height + 12}px` })
    const below = r.bottom + 12 + 40 < innerHeight
    Object.assign(tip.style, { left: `${Math.max(8, Math.min(r.left, innerWidth - 296))}px`, top: below ? `${r.bottom + 12}px` : `${Math.max(8, r.top - 52)}px` })
  }
  place()
  document.documentElement.appendChild(host)
  const timer = setInterval(place, 250)
  const remove = () => {
    clearInterval(timer)
    removeEventListener('keydown', onKey, true)
    removeEventListener('pointerdown', remove, true)
    host.remove()
    if (window[KEY] === handle) delete window[KEY]
  }
  const onKey = (e) => { if (e.key === 'Escape') remove() }
  addEventListener('keydown', onKey, true)
  addEventListener('pointerdown', remove, true)
  setTimeout(remove, 12000)
  const handle = { remove }
  window[KEY] = handle
  return { shown: true }
}
