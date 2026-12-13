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

if (document.body.classList.contains('info-page') && !reducedMotion.matches && 'IntersectionObserver' in window) {
  const observer = new IntersectionObserver(entries => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) continue
      target.classList.add('scroll-revealed')
      observer.unobserve(target)
    }
  }, { rootMargin: '0px 0px 40px 0px' })
  for (const block of document.querySelectorAll('main > section, main > h2, main > p, main > ul, main > .cards')) {
    if (block.getBoundingClientRect().top < innerHeight) continue
    block.classList.add('scroll-reveal')
    observer.observe(block)
  }
}
