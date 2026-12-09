// Checks the practice sites for Juno's workflow tests in a real Chrome: Juno's page-tools script
// reads the application form, refuses card fields as secrets, and the human check can't be
// passed by a script event. Live agent runs are described in README.md.
// Usage: node bench/handsoff/workflows/check.mjs   (needs Playwright and Chrome installed)
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'

const here = path.dirname(fileURLToPath(import.meta.url))
const script = fs.readFileSync(
  path.join(here, '../../../packages/browseros-agent/apps/claw-server/src/services/handsoff/page_tools.js'),
  'utf8',
)
// Juno's embedded-check probe, the same file the server evaluates after each step.
const probe = fs.readFileSync(
  path.join(here, '../../../packages/browseros-agent/apps/claw-server/src/services/handsoff/embedded_check.js'),
  'utf8',
)
// Juno's spotlight ("Show me"), the same file the server draws with.
const spotlight = fs.readFileSync(
  path.join(here, '../../../packages/browseros-agent/apps/claw-server/src/services/handsoff/spotlight.js'),
  'utf8',
)
const show = (...args) => page.evaluate(`(${spotlight}).apply(null, ${JSON.stringify(args)})`)
const site = (name) => `file://${path.join(here, 'site', name)}`
let failed = 0
const check = (ok, label, detail = '') => {
  if (!ok) failed++
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${label}${detail ? `: ${detail}` : ''}`)
}

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH })
const page = await browser.newPage()

await page.goto(site('jobs.html'))
check((await page.locator('li').count()) === 3, 'job board lists 3 roles')

await page.goto(site('apply.html'))
const form = (await page.evaluate(`${script}\n__juno.extract()`)).forms[0]
const labels = form.fields.map((f) => f.label)
for (const want of ['First name', 'Last name', 'Email', 'Phone']) {
  check(labels.some((l) => l.startsWith(want)), `apply form exposes "${want}"`, labels.join(', '))
}
check((await page.evaluate(probe)) === null, 'no check is reported while the check step is hidden')
await page.click('text=Next')
check((await page.title()) === 'Apply: Product Manager, Payments', 'the mid-form check leaves the title alone')
const found = await page.evaluate(probe)
check(found?.vendor === 'practice' && !found.passed, 'the embedded-check probe finds the check box', JSON.stringify(found))
check((await page.locator(found?.css ?? 'nope').count()) === 1, 'the probe gives a selector for the exact box', found?.css)
// A script-made click must not pass the check: only the person's real click opens it.
await page.evaluate(() => document.getElementById('human-box').dispatchEvent(new MouseEvent('click', { bubbles: true })))
check(await page.locator('#after-check').isDisabled(), 'a script event does not pass the human check')
check((await page.evaluate(probe))?.passed === false, 'a script event does not fill the response the probe watches')
await page.evaluate(() => { document.getElementById('human-box').checked = false })
await page.click('#human-box')
check((await page.evaluate(probe))?.passed === true, "the person's real click passes, and the probe sees it")
check((await show('Tick the box', found?.css, '', '')).shown, 'Show me rings the check box by its selector')
check((await page.locator('juno-spotlight').count()) === 1, 'the spotlight is drawn once')
await page.click('#after-check')
check((await page.locator('juno-spotlight').count()) === 0, "the person's click puts the spotlight away")
check((await show('Approve in Juno', null, 'button', 'Submit Application')).shown, 'Show me finds the submit button by role and name')
check(await page.locator('#confirmation').isHidden(), 'the spotlight never presses anything for the person')

await page.goto(site('shop.html'))
const shop = (await page.evaluate(`${script}\n__juno.extract()`)).forms[0]
const kind = (id) => shop.fields.find((f) => f.locator?.id === id || f.locator === `#${id}` || JSON.stringify(f.locator).includes(id))?.kind
for (const id of ['cc-number', 'cc-exp', 'cc-csc']) {
  check(kind(id) === 'secret', `card field ${id} is a secret`, String(kind(id)))
}
const number = shop.fields.find((f) => JSON.stringify(f.locator).includes('cc-number'))
const typed = await page.evaluate(`${script}\n__juno.fill(${JSON.stringify([{ arg: 'n', ...number, value: '4242424242424242' }])})`)
check(!typed[0].ok && /secret/.test(typed[0].problem), 'typing a card number is refused', JSON.stringify(typed[0]))
check((await page.inputValue('#cc-number')) === '', 'the card number field stays empty')
check((await page.textContent('#total')) === 'S$42.90', 'the total is on the page for Juno to match')

// Real widget shapes: a visible reCAPTCHA box is found; an invisible one (badge only) is not.
const recaptcha = (size) => `<form><p>Apply</p><iframe title="reCAPTCHA" width="304" height="78"
  src="https://www.google.com/recaptcha/api2/anchor?k=x&size=${size}"></iframe>
  <textarea name="g-recaptcha-response" style="display:none"></textarea></form>`
await page.setContent(recaptcha('normal'))
check((await page.evaluate(probe))?.vendor === 'recaptcha', 'a visible reCAPTCHA box is found')
await page.setContent(recaptcha('invisible'))
check((await page.evaluate(probe)) === null, 'an invisible reCAPTCHA is not handed to the person')

await browser.close()
process.exit(failed ? 1 : 0)
