const path = require('path')
const fs = require('fs')
const { chromium } = require(path.join(process.env.APPDATA, 'npm/node_modules/@playwright/cli/node_modules/playwright-core'))

const out = path.join(__dirname, '..', 'shorts')
const only = process.argv.slice(2)
fs.mkdirSync(out, { recursive: true })

;(async () => {
  const browser = await chromium.launch({
    channel: 'msedge',
    headless: true,
    args: ['--use-angle=d3d11', '--enable-gpu', '--ignore-gpu-blocklist', '--autoplay-policy=no-user-gesture-required', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--disable-features=CalculateNativeWinOcclusion']
  })
  const context = await browser.newContext({ viewport: { width: 1280, height: 720 }, acceptDownloads: true })
  const page = await context.newPage()
  page.on('console', (m) => { if (m.type() === 'error' || m.text().startsWith('[studio]')) console.log(m.text()) })
  page.on('pageerror', (e) => console.log('PAGEERROR ' + e.message))
  let scene = 'short'
  page.on('console', (m) => { const hit = m.text().match(/recording (\S+)/); if (hit) scene = hit[1] })
  const saves = []
  page.on('download', (d) => {
    const file = path.join(out, scene + '.webm')
    saves.push(d.saveAs(file).then(() => console.log('SAVED ' + file + ' ' + fs.statSync(file).size)))
  })
  await page.goto('http://localhost:3000/?studio=1')
  await page.waitForFunction(() => window.__studio, null, { timeout: 120000 })
  await page.mouse.click(5, 300)
  await page.evaluate((list) => { window.__studio.shoot(list.length ? list : null).catch((e) => console.log('[studio] error: ' + e.message + ' ' + e.stack)) }, only)
  await page.waitForFunction(() => window.__studio.done, null, { timeout: 420000 })
  await Promise.all(saves)
  await browser.close()
})().catch((e) => { console.error(e); process.exit(1) })
