import { settings } from './settings.js'

let busy = false

export function adBreakThen(type, name, done) {
  if (busy) return
  const ads = window.adsbygoogle
  if (!ads?.loaded) return done()
  busy = true
  let finished = false
  const finish = () => {
    if (finished) return
    finished = true
    busy = false
    clearTimeout(fallback)
    done()
  }
  const fallback = setTimeout(finish, 2000)
  ads.push({ sound: settings.masterVolume > 0 ? 'on' : 'off' })
  ads.push({ type, name, beforeAd: () => clearTimeout(fallback), adBreakDone: finish })
}
