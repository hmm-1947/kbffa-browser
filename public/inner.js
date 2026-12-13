const calm = matchMedia('(prefers-reduced-motion: reduce)')
const main = document.querySelector('main')
const banner = document.querySelector('.banner')

let panel = null
for (const node of [...main.children]) {
  if (node.tagName === 'H2') {
    panel = document.createElement('section')
    panel.className = 'panel'
    main.insertBefore(panel, node)
  }
  panel?.append(node)
}

let waiting = false
const draw = () => {
  waiting = false
  if (calm.matches) return
  banner.style.setProperty('--y', Math.min(scrollY, banner.offsetHeight))
  const atEnd = scrollY + innerHeight >= document.documentElement.scrollHeight - 2
  for (const item of document.querySelectorAll('.panel')) {
    const seen = (innerHeight - item.getBoundingClientRect().top) / (innerHeight * .35)
    item.style.setProperty('--p', atEnd ? 1 : Math.min(1, Math.max(0, seen)))
  }
}
const queue = () => {
  if (waiting) return
  waiting = true
  requestAnimationFrame(draw)
}
for (const layer of document.querySelectorAll('[data-depth]')) layer.style.setProperty('--d', layer.dataset.depth)
addEventListener('scroll', queue, { passive: true })
addEventListener('resize', queue)
draw()
