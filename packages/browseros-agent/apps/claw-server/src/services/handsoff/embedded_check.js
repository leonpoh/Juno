// biome-ignore-all lint: Juno's embedded-check probe, evaluated in the isolated world.
// Finds a human check embedded in a page whose title and address look ordinary (a reCAPTCHA,
// hCaptcha or Turnstile box half way down an application form). Reads only: it never clicks,
// never touches the widget, and returns where it is so the inbox can point at it.
(() => {
  const WIDGETS = [
    {
      vendor: 'recaptcha',
      box: 'iframe[src*="/recaptcha/api2/anchor"], iframe[src*="/recaptcha/enterprise/anchor"]',
      response: 'textarea[name="g-recaptcha-response"]',
      hint: 'Tick "I\'m not a robot"',
    },
    {
      vendor: 'hcaptcha',
      box: 'iframe[src*="hcaptcha.com"][src*="frame=checkbox"], iframe[data-hcaptcha-widget-id]',
      response: 'textarea[name="h-captcha-response"]',
      hint: 'Do the hCaptcha check',
    },
    {
      vendor: 'turnstile',
      box: 'iframe[src*="challenges.cloudflare.com"], .cf-turnstile',
      response: 'input[name="cf-turnstile-response"]',
      hint: 'Do the Cloudflare check',
    },
    {
      // Juno's practice sites (bench/handsoff/workflows) use this marker.
      vendor: 'practice',
      box: '[data-juno-check]',
      response: 'input[name="juno-check-response"]',
      hint: 'Tick the box to show you are human',
    },
  ];
  const shown = (el) => {
    if (/[?&]size=invisible/.test(el.getAttribute('src') || '')) return false;
    const rect = el.getBoundingClientRect();
    if (rect.width < 16 || rect.height < 16) return false;
    for (let node = el; node && node.nodeType === 1; node = node.parentElement) {
      const style = getComputedStyle(node);
      if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) {
        return false;
      }
    }
    return true;
  };
  const selector = (el) => {
    if (el.id && document.querySelectorAll(`#${CSS.escape(el.id)}`).length === 1) {
      return `#${CSS.escape(el.id)}`;
    }
    const parts = [];
    for (let node = el; node && node !== document.body; node = node.parentElement) {
      const tag = node.tagName.toLowerCase();
      const parent = node.parentElement;
      if (!parent) break;
      const same = [...parent.children].filter((child) => child.tagName === node.tagName);
      parts.unshift(same.length > 1 ? `${tag}:nth-of-type(${same.indexOf(node) + 1})` : tag);
      if (node.id) {
        parts[0] = `#${CSS.escape(node.id)}`;
        break;
      }
    }
    return parts.join(' > ');
  };
  for (const widget of WIDGETS) {
    for (const box of document.querySelectorAll(widget.box)) {
      if (!shown(box)) continue;
      const scope = box.closest('form') || document;
      const field = scope.querySelector(widget.response) || document.querySelector(widget.response);
      const passed = Boolean(field && typeof field.value === 'string' && field.value.length > 0);
      return { vendor: widget.vendor, css: selector(box), hint: widget.hint, passed };
    }
  }
  return null;
})()
