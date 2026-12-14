import { CONFIG } from "./config.js"

// One banner slot pinned to the bottom of the server list. Shows nothing until MENU_ADS.slot is set
// (on localhost it shows a placeholder so the layout can be checked).
export function mountServerListAd(box) {
  const c = CONFIG.MENU_ADS || {}
  if (c.client && c.slot) {
    if (!document.querySelector(`script[src*="adsbygoogle.js"]`)) {
      const s = document.createElement("script")
      s.async = true
      s.crossOrigin = "anonymous"
      s.src = `https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js?client=${encodeURIComponent(c.client)}`
      document.head.append(s)
    }
    const ins = document.createElement("ins")
    ins.className = "adsbygoogle"
    ins.style.display = "block"
    ins.style.width = "100%"
    ins.style.height = "100%"
    ins.setAttribute("data-ad-client", c.client)
    ins.setAttribute("data-ad-slot", c.slot)
    ins.setAttribute("data-ad-format", "horizontal")
    ins.setAttribute("data-full-width-responsive", "true")
    box.append(ins)
    box.hidden = false
    try { (window.adsbygoogle = window.adsbygoogle || []).push({}) } catch {}
  } else if (["localhost", "127.0.0.1"].includes(location.hostname)) {
    box.textContent = "Ad slot (set CONFIG.MENU_ADS.slot)"
    box.classList.add("sl-ad-ph")
    box.hidden = false
  }
}
