export function mountTouchControls(canvas, actions) {
  const root = document.getElementById('touchControls')
  const stick = root.querySelector('[data-stick]')
  const thumb = stick.firstElementChild
  const held = new Set()
  let movePointer = null
  let lookPointer = null
  let lastX = 0
  let lastY = 0
  let fwd = 0
  let strafe = 0
  let mode = ''
  const isTouch = matchMedia('(pointer: coarse)').matches

  const stopMove = () => {
    movePointer = null
    fwd = strafe = 0
    thumb.style.transform = ''
  }
  function move(event) {
    const rect = stick.getBoundingClientRect()
    const radius = rect.width * 0.32
    const x = (event.clientX - rect.left - rect.width / 2) / radius
    const y = (event.clientY - rect.top - rect.height / 2) / radius
    const magnitude = Math.hypot(x, y)
    const scale = magnitude > 0.14 ? Math.min(1, (magnitude - 0.14) / 0.86) / magnitude : 0
    strafe = -x * scale
    fwd = -y * scale
    thumb.style.transform = `translate(${-strafe * radius}px, ${-fwd * radius}px)`
  }
  stick.addEventListener('pointerdown', event => {
    if (mode !== 'play' || movePointer !== null) return
    event.preventDefault()
    movePointer = event.pointerId
    stick.setPointerCapture(movePointer)
    move(event)
  })
  stick.addEventListener('pointermove', event => { if (event.pointerId === movePointer) move(event) })
  for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    stick.addEventListener(type, event => { if (event.pointerId === movePointer) stopMove() })
    canvas.addEventListener(type, event => { if (event.pointerId === lookPointer) lookPointer = null })
  }

  canvas.addEventListener('pointerdown', event => {
    if (mode !== 'play' || event.pointerType !== 'touch' || lookPointer !== null) return
    event.preventDefault()
    lookPointer = event.pointerId
    lastX = event.clientX
    lastY = event.clientY
    canvas.setPointerCapture(lookPointer)
  })
  canvas.addEventListener('pointermove', event => {
    if (event.pointerId !== lookPointer || mode !== 'play') return
    actions.look(event.clientX - lastX, event.clientY - lastY)
    lastX = event.clientX
    lastY = event.clientY
  })

  const buttons = [...root.querySelectorAll('[data-hold]')]
  for (const button of buttons) {
    const action = button.dataset.hold
    let pointer = null
    button.addEventListener('pointerdown', event => {
      if (mode !== 'play' || pointer !== null) return
      event.preventDefault()
      pointer = event.pointerId
      button.setPointerCapture(pointer)
      held.add(action)
      button.classList.add('pressed')
      actions.press(action)
    })
    for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) {
      button.addEventListener(type, event => {
        if (event.pointerId !== pointer) return
        pointer = null
        held.delete(action)
        button.classList.remove('pressed')
      })
    }
  }
  root.addEventListener('click', event => {
    const action = event.target.closest('[data-touch-action]')?.dataset.touchAction
    if (action) actions[action]?.()
  })
  // Keep the soft keyboard up until the chat action handles the message.
  root.querySelector('.touch-chat').addEventListener('pointerdown', event => event.preventDefault())

  const reset = () => {
    stopMove()
    lookPointer = null
    held.clear()
    for (const button of buttons) button.classList.remove('pressed')
  }
  addEventListener('blur', reset)
  document.addEventListener('visibilitychange', () => { if (document.hidden) reset() })

  return {
    isTouch,
    get fwd() { return fwd },
    get strafe() { return strafe },
    held: action => held.has(action),
    update(next) {
      if (!isTouch || next === mode) return
      if (next !== 'play') reset()
      mode = next
      root.dataset.mode = mode
      root.hidden = !mode
    }
  }
}
