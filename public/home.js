const still = matchMedia('(prefers-reduced-motion: reduce)')
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v))
const span = (p, a, b) => clamp((p - a) / (b - a))
const $ = s => document.querySelector(s)
const $$ = s => [...document.querySelectorAll(s)]
const hero = $('.hero')
const knock = $('.knock')
const kit = $('.kit')
const track = $('.track')
const pk = $('.pk')
const course = $('.course')
const runner = $('.runner')
const checkpoint = $('.checkpoint')
const rivalStick = $('.victim img')
const pearl = $('.pearl')
const attacker = $('.attacker')
const stick = $('.attacker img')
const victim = $('.victim')
const arena = $('.arena')
const burst = $('.burst')
const altitude = $('.altitude b')
const killfeed = $('.killfeed')

const platforms = [0, 40, 95, 55, 125, 85, 160, 110, 170].map((h, i) => [i * 190, h])
const checkpoints = [0, 3, 6, 8]
for (const [i, [x, y]] of platforms.entries()) {
  const block = document.createElement('i')
  block.className = checkpoints.includes(i) ? 'plat goal' : 'plat'
  block.style.left = `${x}px`
  block.style.bottom = `${y}px`
  course.append(block)
}

const progress = el => clamp(-el.getBoundingClientRect().top / Math.max(1, el.offsetHeight - innerHeight))
const entered = el => span(innerHeight - el.getBoundingClientRect().top, innerHeight * .1, innerHeight * .75)
const light = (nodes, count) => nodes.forEach((node, i) => node.classList.toggle('on', i < count))
const only = (nodes, index) => nodes.forEach((node, i) => node.classList.toggle('on', i === index))

function render() {
  queued = false
  if (still.matches) return
  hero.style.setProperty('--y', Math.min(scrollY, hero.offsetHeight))

  const k = progress(knock)
  const approach = span(k, 0, .14)
  const swing = span(k, .14, .22)
  const fly = span(k, .22, .4)
  const drop = span(k, .4, .52)
  const toss = span(k, .4, .52)
  const back = k >= .52
  const revenge = span(k, .57, .66)
  const launch = span(k, .65, .8)
  const fall = span(k, .75, .92)
  const width = arena.offsetWidth
  const body = victim.offsetWidth
  const swingAngle = v => v < .5 ? -v * 120 : -60 + (v - .5) * 180
  const flightY = -Math.sin(fly * Math.PI * .8) * 130 + drop * 150
  const landing = -width * .32
  attacker.style.transform = `translate(${approach * width * .3 + launch * width * .46}px, ${-Math.sin(launch * Math.PI * .8) * 110 + fall * innerHeight * .8}px) rotate(${launch * 360 + fall * 400}deg)`
  stick.style.transform = `rotate(${swingAngle(swing)}deg)`
  victim.style.transform = back ? `translate(${landing}px, 0)` : `translate(${fly * width * .34}px, ${flightY}px) rotate(${fly * 360}deg)`
  rivalStick.style.opacity = back ? 1 : 0
  rivalStick.style.transform = `rotate(${swingAngle(revenge)}deg)`
  const from = width * .88
  const to = width * .22 + body / 2
  pearl.style.opacity = toss > 0 && toss < 1 ? 1 : 0
  pearl.style.transform = `translate(${from + (to - from) * toss}px, ${flightY * (1 - toss) - Math.sin(toss * Math.PI) * 140}px) rotate(${toss * 720}deg)`
  const first = span(k, .2, .23) * (1 - span(k, .23, .3))
  const warp = span(k, .515, .53) * (1 - span(k, .53, .6))
  const second = span(k, .63, .66) * (1 - span(k, .66, .73))
  const flash = Math.max(first, warp, second)
  burst.style.opacity = flash
  burst.style.scale = .5 + flash
  burst.style.left = warp ? '20%' : second ? '34%' : '55%'
  burst.style.background = warp ? '#b96bff' : '#fff'
  arena.style.translate = `calc(-50% + ${Math.max(first, second) * Math.sin(k * 900) * 12}px) 0`
  altitude.textContent = Math.round(64 - fall * 128)
  killfeed.style.opacity = span(k, .9, .95)
  only($$('.beat'), k < .14 ? 0 : k < .4 ? 1 : k < .65 ? 2 : 3)

  const p = progress(pk)
  const hop = span(p, .06, .94) * (platforms.length - 1)
  const at = Math.min(platforms.length - 2, Math.floor(hop))
  const f = hop - at
  const a = platforms[at]
  const b = platforms[at + 1]
  const x = a[0] + (b[0] - a[0]) * f
  const y = a[1] + (b[1] - a[1]) * f + Math.sin(f * Math.PI) * 90
  runner.style.transform = `translate(${x}px, ${-y}px)`
  course.style.transform = `translateX(${innerWidth * .4 - x}px)`
  const reached = checkpoints.filter(i => hop >= i - .02).length - 1
  checkpoint.textContent = reached === 0 ? 'Start' : reached === checkpoints.length - 1 ? 'Course complete' : `Checkpoint ${reached}`
  for (const shot of $$('.shot')) shot.style.setProperty('--p', entered(shot))

  for (const card of $$('.card')) card.style.setProperty('--p', entered(card))
  light($$('.steps i'), Math.round(span(innerHeight - $('.steps').getBoundingClientRect().top, innerHeight * .2, innerHeight * .8) * 5))

  const t = progress(kit)
  track.style.transform = `translateX(${-span(t, .08, .92) * Math.max(0, track.offsetWidth - innerWidth)}px)`
  only($$('.hotbar i'), Math.round(span(t, .08, .92) * 4))

  only($$('kbd'), Math.min(4, Math.floor(span(innerHeight - $('.keys').getBoundingClientRect().top, innerHeight * .15, innerHeight * .85) * 5)))
}

let queued = false
const request = () => {
  if (queued) return
  queued = true
  requestAnimationFrame(render)
}
addEventListener('scroll', request, { passive: true })
addEventListener('resize', request)
addEventListener('pointermove', event => {
  if (still.matches || event.pointerType !== 'mouse') return
  hero.style.setProperty('--mx', event.clientX / innerWidth - .5)
}, { passive: true })
for (const layer of $$('[data-depth]')) layer.style.setProperty('--d', layer.dataset.depth)
render()
