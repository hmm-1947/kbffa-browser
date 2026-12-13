const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)')

document.addEventListener('click', event => {
  const link = event.target.closest?.('a[data-page-transition]')
  if (!link || reducedMotion.matches || event.defaultPrevented || event.button !== 0 ||
      event.metaKey || event.ctrlKey || event.shiftKey || event.altKey ||
      link.target || link.hasAttribute('download') || link.origin !== location.origin ||
      link.pathname === location.pathname) return

  event.preventDefault()
  document.documentElement.classList.add('page-leaving')
  setTimeout(() => location.assign(link.href), 180)
})

addEventListener('pageshow', () => document.documentElement.classList.remove('page-leaving'))
