// Juno page tools: the DOM half. Two entry points share these helpers:
//   __junoExtract()        -> { url, title, forms: [...] } describing every visible form field
//   __junoFill(fields)     -> per-field results after setting values and reading them back
// Runs in BrowserOS's isolated world (DOM only, invisible to the page's scripts). Secrets are
// never read or written here: password, one-time-code and card fields are listed as "secret"
// with no value, and filling them is refused.
const __juno = (() => {
  const text = (s) => (s || '').replace(/\s+/g, ' ').trim()
  const SECRET_AC = /^(cc-|one-time-code|current-password|new-password)/
  const SECRET_NAME =
    /(pass(word|code)|otp|one.?time|verification.?code|card.?(number|no)|cvv|cvc|security.?code)/i
  const visible = (el) => {
    const r = el.getBoundingClientRect()
    const s = getComputedStyle(el)
    return (
      (r.width > 0 || r.height > 0) &&
      s.visibility !== 'hidden' &&
      s.display !== 'none'
    )
  }
  // biome-ignore lint/complexity/noExcessiveCognitiveComplexity: a label search reads best as one ordered list of fallbacks
  const labelOf = (el, group = false) => {
    if (group) {
      const g = el.closest('fieldset,[role=radiogroup],[role=group]')
      const name =
        g &&
        (g.getAttribute('aria-label') ||
          g.querySelector('legend,[role=heading]')?.innerText)
      if (name && text(name)) return text(name)
      const p = (g || el.closest('div') || el).previousElementSibling
      if (p && text(p.innerText) && text(p.innerText).length < 200)
        return text(p.innerText)
    }
    if (el.id) {
      const l = document.querySelector(`label[for="${CSS.escape(el.id)}"]`)
      if (l && text(l.innerText)) return text(l.innerText)
    }
    const wrap = el.closest('label')
    if (wrap && text(wrap.innerText)) return text(wrap.innerText)
    const al = el.getAttribute('aria-label')
    if (al && text(al)) return text(al)
    const lb = el.getAttribute('aria-labelledby')
    if (lb) {
      const t = lb
        .split(/\s+/)
        .map((id) => document.getElementById(id))
        .filter(Boolean)
        .map((n) => n.innerText)
        .join(' ')
      if (text(t)) return text(t)
    }
    if (el.type === 'radio' || el.type === 'checkbox') {
      const group = el.closest('fieldset,[role=radiogroup],[role=group]')
      const lg = group?.querySelector('legend,[role=heading],label')
      if (lg && text(lg.innerText)) return text(lg.innerText)
    }
    if (el.placeholder) return text(el.placeholder)
    if (el.title) return text(el.title)
    let p = el.parentElement
    for (let i = 0; i < 4 && p; i++, p = p.parentElement) {
      const l = p.querySelector('label,legend,[class*="label" i]')
      if (l && !l.contains(el) && text(l.innerText)) return text(l.innerText)
    }
    return text(el.name || el.id || '')
  }
  const locator = (el) => {
    const tag = el.tagName.toLowerCase()
    if (
      el.id &&
      document.querySelectorAll(`#${CSS.escape(el.id)}`).length === 1
    )
      return `#${CSS.escape(el.id)}`
    for (const a of ['data-automation-id', 'data-qa', 'data-testid', 'name']) {
      const v = el.getAttribute(a)
      if (!v) continue
      const sel = `${tag}[${a}="${CSS.escape(v)}"]`
      if (
        el.type === 'radio' ||
        el.type === 'checkbox' ||
        document.querySelectorAll(sel).length === 1
      )
        return sel
    }
    const parts = []
    for (
      let n = el;
      n && n.nodeType === 1 && n !== document.body;
      n = n.parentElement
    ) {
      let i = 1
      for (let s = n.previousElementSibling; s; s = s.previousElementSibling)
        if (s.tagName === n.tagName) i++
      parts.unshift(`${n.tagName.toLowerCase()}:nth-of-type(${i})`)
    }
    return `body > ${parts.join(' > ')}`
  }
  const kindOf = (el) => {
    const tag = el.tagName.toLowerCase()
    const type = (el.getAttribute('type') || '').toLowerCase()
    const ac = (el.getAttribute('autocomplete') || '').toLowerCase()
    if (
      type === 'password' ||
      SECRET_AC.test(ac) ||
      SECRET_NAME.test(
        `${el.name} ${el.id} ${el.getAttribute('aria-label') || ''}`,
      )
    )
      return 'secret'
    if (tag === 'select') return el.multiple ? 'multi_select' : 'select'
    if (tag === 'textarea') return 'long_text'
    if (el.isContentEditable) return 'long_text'
    if (
      el.getAttribute('role') === 'combobox' ||
      el.getAttribute('aria-autocomplete') ||
      el.getAttribute('aria-haspopup') === 'listbox'
    )
      return 'search_choice'
    if (
      [
        'email',
        'tel',
        'url',
        'number',
        'date',
        'datetime-local',
        'month',
        'time',
        'checkbox',
        'radio',
        'file',
        'range',
      ].includes(type)
    )
      return type === 'datetime-local' ? 'date' : type
    return 'text'
  }
  const currentValue = (el, kind) => {
    if (kind === 'secret' || kind === 'file')
      return kind === 'file'
        ? el.files?.length
          ? el.files[0].name
          : ''
        : undefined
    if (kind === 'checkbox' || kind === 'radio') return el.checked
    if (kind === 'select') {
      const o = el.selectedIndex >= 0 ? el.options[el.selectedIndex] : null
      return o && o.value !== '' ? text(o.text) : ''
    }
    if (el.isContentEditable) return text(el.innerText).slice(0, 300)
    return String(el.value || '').slice(0, 300)
  }
  const formName = (form) => {
    const tn =
      form.getAttribute &&
      (form.getAttribute('toolname') || form.getAttribute('aria-label'))
    if (tn) return text(tn)
    // A heading inside the form, else one just before it. Legends name field groups, not forms.
    const h = form.querySelector?.('h1,h2,h3')
    if (h && text(h.innerText)) return text(h.innerText)
    let p = form.previousElementSibling
    for (let i = 0; i < 3 && p; i++, p = p.previousElementSibling)
      if (/^H[1-4]$/.test(p.tagName) && text(p.innerText))
        return text(p.innerText)
    return ''
  }
  const submitOf = (root) => {
    const buttons = [
      ...root.querySelectorAll('button,input[type=submit],[role=button]'),
    ].filter(visible)
    const sub =
      buttons.find((b) => (b.type || '').toLowerCase() === 'submit') ||
      buttons.find((b) =>
        /submit|apply|continue|next|save|sign up|create/i.test(
          b.innerText || b.value || '',
        ),
      )
    return sub
      ? text(sub.innerText || sub.value || sub.getAttribute('aria-label'))
      : ''
  }
  const FIELD =
    'input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=reset]):not([type=image]),select,textarea,[contenteditable=""],[contenteditable=true],[role=combobox],[role=textbox]'
  const extract = () => {
    const seen = new Set()
    const groups = []
    const roots = [...document.forms].filter(
      (f) => visible(f) || f.querySelector('input[type=file]'),
    )
    // biome-ignore lint/complexity/noExcessiveCognitiveComplexity: one pass over the fields keeps radio and checkbox grouping in page order
    const describe = (root, isForm) => {
      const fields = []
      const radios = new Map()
      for (const el of root.querySelectorAll(FIELD)) {
        if (seen.has(el)) continue
        if (el.closest('[aria-hidden=true]') && el.type !== 'file') continue
        const kind = kindOf(el)
        if (kind !== 'file' && !visible(el)) continue
        if (el.disabled) continue
        seen.add(el)
        if (
          (kind === 'radio' || kind === 'checkbox') &&
          el.name &&
          root.querySelectorAll(`input[name="${CSS.escape(el.name)}"]`).length >
            1
        ) {
          const key = `${kind}:${el.name}`
          let g = radios.get(key)
          if (!g) {
            g = {
              label: labelOf(el, true),
              kind: kind === 'radio' ? 'choice' : 'multi_choice',
              locator: `input[name="${CSS.escape(el.name)}"]`,
              required: el.required,
              options: [],
              value: kind === 'radio' ? '' : [],
            }
            radios.set(key, g)
            fields.push(g)
          }
          const own =
            (el.id &&
              document.querySelector(`label[for="${CSS.escape(el.id)}"]`)) ||
            el.closest('label')
          const opt = text(own ? own.innerText : el.value)
          g.options.push(opt)
          if (el.checked) {
            if (kind === 'radio') g.value = opt
            else g.value.push(opt)
          }
          continue
        }
        const field = {
          label: labelOf(el),
          kind,
          locator: locator(el),
          required: el.required || el.getAttribute('aria-required') === 'true',
        }
        if (kind === 'select' || kind === 'multi_select')
          field.options = [...el.options]
            .map((o) => text(o.text))
            .filter((t) => t && !/^(select|choose|please select|--)/i.test(t))
            .slice(0, 80)
        for (const a of ['min', 'max', 'pattern', 'maxlength', 'accept'])
          if (el.getAttribute(a)) field[a] = el.getAttribute(a)
        const v = currentValue(el, kind)
        if (v !== undefined && v !== '' && v !== false) field.value = v
        fields.push(field)
        if (fields.length > 150) break
      }
      if (fields.length)
        groups.push({
          name: isForm ? formName(root) : '',
          webmcp:
            isForm && root.getAttribute('toolname')
              ? {
                  name: root.getAttribute('toolname'),
                  description: root.getAttribute('tooldescription') || '',
                }
              : null,
          submit: submitOf(root),
          fields,
        })
    }
    for (const f of roots) describe(f, true)
    describe(document.body, false)
    return { url: location.href, title: document.title, forms: groups }
  }

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  const norm = (s) => text(s).toLowerCase()
  const matchOption = (options, want) => {
    const w = norm(want)
    return (
      options.find((o) => norm(o.label) === w) ||
      options.find((o) => norm(o.value) === w) ||
      options.find((o) => norm(o.label).startsWith(w)) ||
      options.find((o) => norm(o.label).includes(w))
    )
  }
  const setNative = (el, value) => {
    const proto =
      el.tagName === 'TEXTAREA'
        ? HTMLTextAreaElement.prototype
        : el.tagName === 'SELECT'
          ? HTMLSelectElement.prototype
          : HTMLInputElement.prototype
    const setter = Object.getOwnPropertyDescriptor(proto, 'value').set
    el.focus()
    setter.call(el, value)
    el.dispatchEvent(new Event('input', { bubbles: true }))
    el.dispatchEvent(new Event('change', { bubbles: true }))
  }
  const press = (el) => {
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup'])
      el.dispatchEvent(
        new MouseEvent(type, { bubbles: true, cancelable: true, view: window }),
      )
    el.click()
  }
  const visibleOptions = () =>
    [
      ...document.querySelectorAll(
        '[role=option],[role=menuitem],[data-automation-id=promptOption],li[id*=option i]',
      ),
    ].filter(visible)
  const truthy = (v) =>
    v === true || /^(true|yes|y|1|on|checked)$/i.test(String(v))
  // biome-ignore lint/complexity/noExcessiveCognitiveComplexity: one widget handler per field kind, kept together so the fallback order is visible
  const fillOne = async (f) => {
    const kind = f.kind
    if (kind === 'secret')
      return {
        ok: false,
        problem:
          'secret field: passwords and codes go through the credentials tool or the person',
      }
    if (kind === 'file')
      return {
        ok: false,
        problem:
          'file field: use the upload tool with a file the person allowed',
      }
    if (kind === 'choice' || kind === 'multi_choice') {
      const inputs = [...document.querySelectorAll(f.locator)]
      const wants =
        kind === 'choice'
          ? [f.value]
          : Array.isArray(f.value)
            ? f.value
            : String(f.value).split(/\s*,\s*/)
      const opts = inputs.map((el) => {
        const own =
          (el.id &&
            document.querySelector(`label[for="${CSS.escape(el.id)}"]`)) ||
          el.closest('label')
        return {
          el,
          label: text(own ? own.innerText : el.value),
          value: el.value,
        }
      })
      const picked = []
      for (const want of wants) {
        const o = matchOption(opts, want)
        if (!o)
          return {
            ok: false,
            problem: `no option "${want}"`,
            options: opts.map((x) => x.label),
          }
        if (!o.el.checked) press(o.el)
        picked.push(o.label)
      }
      const now = opts.filter((o) => o.el.checked).map((o) => o.label)
      return {
        ok: picked.every((p) => now.includes(p)),
        readBack: kind === 'choice' ? now[0] || '' : now,
      }
    }
    const el = document.querySelector(f.locator)
    if (!el)
      return {
        ok: false,
        problem: 'field not found; the page changed, call page tools again',
      }
    el.scrollIntoView({ block: 'center' })
    if (kind === 'checkbox') {
      if (el.checked !== truthy(f.value)) press(el)
      return { ok: el.checked === truthy(f.value), readBack: el.checked }
    }
    if (kind === 'select' || kind === 'multi_select') {
      const opts = [...el.options].map((o) => ({
        o,
        label: o.text,
        value: o.value,
      }))
      const o = matchOption(opts, f.value)
      if (!o)
        return {
          ok: false,
          problem: `no option "${f.value}"`,
          options: opts.map((x) => text(x.label)).slice(0, 40),
        }
      setNative(el, o.value)
      return {
        ok: el.value === o.value,
        readBack: text(
          el.options[el.selectedIndex] ? el.options[el.selectedIndex].text : '',
        ),
      }
    }
    if (kind === 'search_choice') {
      if (el.tagName === 'INPUT') setNative(el, String(f.value))
      else press(el)
      el.dispatchEvent(
        new KeyboardEvent('keydown', { bubbles: true, key: 'ArrowDown' }),
      )
      for (let i = 0; i < 12; i++) {
        await sleep(150)
        const o = matchOption(
          visibleOptions().map((n) => ({
            n,
            label: n.innerText,
            value: n.getAttribute('data-value') || '',
          })),
          f.value,
        )
        if (o) {
          press(o.n)
          await sleep(200)
          const back = el.tagName === 'INPUT' ? el.value : text(el.innerText)
          return {
            ok: true,
            readBack: text(back) || text(o.label),
            picked: text(o.label),
          }
        }
      }
      return {
        ok: false,
        problem:
          'typed, but no matching suggestion appeared; use act on this field',
        readBack: el.value || '',
      }
    }
    if (el.isContentEditable) {
      el.focus()
      document.execCommand('selectAll', false)
      document.execCommand('insertText', false, String(f.value))
      return {
        ok: norm(el.innerText) === norm(f.value),
        readBack: text(el.innerText).slice(0, 300),
      }
    }
    let value = String(f.value)
    if (kind === 'date' && !/^\d{4}-\d{2}-\d{2}/.test(value)) {
      const d = new Date(value)
      // Local date parts: toISOString would shift the day in timezones east of UTC.
      const pad = (n) => String(n).padStart(2, '0')
      if (!Number.isNaN(d.getTime()))
        value = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
    }
    setNative(el, value)
    el.dispatchEvent(new Event('blur', { bubbles: true }))
    const back = String(el.value)
    // Masked inputs (phone formats) change the text but keep the digits.
    const digits = (s) => s.replace(/\D/g, '')
    const ok =
      back === value ||
      (kind === 'tel' && digits(back).endsWith(digits(value).slice(-8))) ||
      norm(back) === norm(value)
    return ok
      ? { ok, readBack: back.slice(0, 300) }
      : {
          ok,
          readBack: back.slice(0, 300),
          problem:
            el.validationMessage ||
            'value did not stick; use act on this field',
        }
  }
  const fill = async (fields) => {
    const results = []
    // In order, so linked fields (country, then state) see their parent's value first.
    for (const f of fields) {
      try {
        results.push({ arg: f.arg, ...(await fillOne(f)) })
      } catch (e) {
        results.push({
          arg: f.arg,
          ok: false,
          problem: String(e?.message ? e.message : e),
        })
      }
      await sleep(60)
    }
    return results
  }
  return { extract, fill }
})()
