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
await page.click('text=Next')
check((await page.title()) === 'Please verify you are human', 'step 2 shows the check title Juno detects')
// A script-made click must not pass the check: only the person's real click opens it.
await page.evaluate(() => document.getElementById('human-box').dispatchEvent(new MouseEvent('click', { bubbles: true })))
check(await page.locator('#after-check').isDisabled(), 'a script event does not pass the human check')
check((await page.locator('[data-juno-check]').count()) === 1, 'the check has a stable element to spotlight')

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

await browser.close()
process.exit(failed ? 1 : 0)
