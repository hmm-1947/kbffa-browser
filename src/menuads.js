import { CONFIG } from './config.js'

const cfg = () => CONFIG.MENU_ADS || {}
const guiScale = () => parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--s')) || 1

let adsenseLoaded = false
const loadAdsense = (client) => {
  if (adsenseLoaded) return
  adsenseLoaded = true
  if (document.querySelector('script[src*="adsbygoogle.js"]')) return
  const s = document.createElement('script')
  s.async = true
  s.crossOrigin = 'anonymous'
  s.src = `https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js?client=${encodeURIComponent(client)}`
  document.head.append(s)
}

const el = (tag, cls, text) => {
  const e = document.createElement(tag)
  if (cls) e.className = cls
  if (text !== undefined) e.textContent = text
  return e
}

const placeholder = (box, w, h) => {
  box.replaceChildren()
  const p = el('div', 'ad-placeholder')
  p.append(el('div', 'ad-ph-star', '\u2605'), el('div', 'ad-ph-title', 'YOUR AD HERE'), el('div', 'ad-ph-sub', `${w} x ${h}`), el('div', 'ad-ph-cta', 'Premium placement'))
  box.append(p)
}

const fillSlot = (box, slot, w, h) => {
  const c = cfg()
  box.replaceChildren()
  if (c.client && slot.slot) {
    loadAdsense(c.client)
    const ins = el('ins', 'adsbygoogle')
    ins.style.display = 'inline-block'
    ins.style.width = w + 'px'
    ins.style.height = h + 'px'
    ins.setAttribute('data-ad-client', c.client)
    ins.setAttribute('data-ad-slot', slot.slot)
    box.append(ins)
    try { (window.adsbygoogle = window.adsbygoogle || []).push({}) } catch {}
    return
  }
  if (!slot.image) return placeholder(box, w, h)
  const holder = el(slot.href ? 'a' : 'div', 'ad-link')
  if (slot.href) {
    holder.href = slot.href
    holder.target = '_blank'
    holder.rel = 'noopener sponsored'
  }
  const img = el('img', 'ad-img')
  img.alt = 'Advertisement'
  img.draggable = false
  img.addEventListener('error', () => placeholder(box, w, h))
  img.src = slot.image
  holder.append(img)
  box.append(holder)
}

const buildSide = (side) => {
  const wrap = el('aside', `ad-side ad-${side}`)
  const frame = el('div', 'ad-frame')
  const tag = el('div', 'ad-tag', 'ADVERTISEMENT')
  const body = el('div', 'ad-body')
  frame.append(tag, body)
  wrap.append(frame)
  return { wrap, body }
}

export function mountMenuAds(menu, serverList = menu) {
  const c = cfg()
  const sides = [
    { side: 'left', slot: c.left || {} },
    { side: 'right', slot: c.right || {} }
  ].map((d) => ({ ...d, ...buildSide(d.side), w: 0, h: 0 }))
  for (const d of sides) menu.append(d.wrap)

  const layout = () => {
    const s = guiScale()
    const list = serverList.getBoundingClientRect()
    const pauseMenu = menu === serverList
    const centerWidth = pauseMenu ? list.width : 305 * s
    const width = pauseMenu ? innerWidth : list.width
    const height = pauseMenu ? innerHeight : list.height
    const avail = (width - centerWidth) / 2 - 52
    const base = c.width || 300
    const ratio = (c.height || 250) / base
    for (const d of sides) {
      const w = Math.floor(Math.min(base, avail, (height - 52) / ratio))
      const fixedSize = c.client && d.slot.slot
      if (!list.width || w < 120 || (fixedSize && w < base)) {
        d.wrap.style.display = 'none'
        continue
      }
      const h = Math.round(w * ratio)
      d.wrap.style.display = 'block'
      d.wrap.style.top = pauseMenu ? '50%' : list.top + list.height / 2 + 'px'
      d.wrap.style.setProperty('--ad-w', w + 'px')
      d.wrap.style.setProperty('--ad-h', h + 'px')
      if (d.w !== base || d.h !== (c.height || 250)) {
        d.w = base
        d.h = c.height || 250
        fillSlot(d.body, d.slot, d.w, d.h)
      }
    }
  }
  new ResizeObserver(layout).observe(serverList)
  if (menu === serverList) addEventListener('resize', layout)
  layout()
}
