// Runs Juno's page-tools script (apps/claw-server/src/services/handsoff/page_tools.js) against a
// local Greenhouse-like form in a real Chrome and checks every widget kind fills and reads back.
// Usage: node bench/handsoff/page-tools/check.mjs   (needs Playwright and Chrome installed)
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'

const here = path.dirname(fileURLToPath(import.meta.url))
const script = fs.readFileSync(
  path.join(here, '../../../packages/browseros-agent/apps/claw-server/src/services/handsoff/page_tools.js'),
  'utf8',
)
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH })
const page = await browser.newPage()
await page.goto(`file://${path.join(here, 'greenhouse-like.html')}`)
const extracted = await page.evaluate(`${script}\n__juno.extract()`)
const field = (label) => extracted.forms[0].fields.find((f) => f.label.startsWith(label))
const wants = [
  ['First Name', 'Leon', 'Leon'],
  ['Email', 'leon+greenhouse@gmail.com', 'leon+greenhouse@gmail.com'],
  ['Phone', '+65 9123 4567', '+65 9123 4567'],
  ['Are you', 'Yes', 'Yes'],
  ['How did', 'LinkedIn', 'LinkedIn'],
  ['I agree', true, true],
  ['School', 'Nanyang Technological University', 'Nanyang Technological University'],
  ['Earliest', '1 March 2027', '2027-03-01'],
]
const fills = wants.map(([label, value], i) => ({ arg: `f${i}`, ...field(label), value }))
fills.push({ arg: 'pw', ...field('Password'), value: 'never' })
const results = await page.evaluate(`${script}\n__juno.fill(${JSON.stringify(fills)})`)
await browser.close()
let failed = 0
for (const [i, [label, , expected]] of wants.entries()) {
  const r = results[i]
  const ok = r.ok && JSON.stringify(r.readBack) === JSON.stringify(expected)
  if (!ok) failed++
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${label}: ${JSON.stringify(r)}`)
}
const secret = results.at(-1)
const secretOk = !secret.ok && /secret/.test(secret.problem)
if (!secretOk) failed++
console.log(`${secretOk ? 'ok  ' : 'FAIL'} Password refused: ${JSON.stringify(secret)}`)
console.log(extracted.forms[0].name === 'Apply for this Job' ? 'ok   form named from its heading' : `FAIL form name ${extracted.forms[0].name}`)
process.exit(failed ? 1 : 0)
