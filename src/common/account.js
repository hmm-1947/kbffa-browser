const sdk = 'https://www.gstatic.com/firebasejs/11.10.0/'
let account
let authApi
let pending = false
const button = document.getElementById('googleAccount')
const gSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><path fill="#EA4335" d="M24 9.5c3.5 0 6.6 1.2 9.1 3.6l6.8-6.8C35.8 2.4 30.3 0 24 0 14.6 0 6.5 5.4 2.6 13.2l7.9 6.1C12.4 13.6 17.7 9.5 24 9.5z"/><path fill="#4285F4" d="M46.5 24.5c0-1.6-.1-3.1-.4-4.5H24v9h12.7c-.6 3-2.3 5.5-4.8 7.2l7.5 5.8c4.4-4.1 7.1-10.1 7.1-17.5z"/><path fill="#FBBC05" d="M10.5 28.7c-.5-1.4-.8-3-.8-4.7s.3-3.3.8-4.7l-7.9-6.1C.9 16.4 0 20.1 0 24s.9 7.6 2.6 10.8l7.9-6.1z"/><path fill="#34A853" d="M24 48c6.5 0 11.9-2.1 15.9-5.8l-7.5-5.8c-2.1 1.4-4.8 2.3-8.4 2.3-6.3 0-11.6-4.1-13.5-9.8l-7.9 6.1C6.5 42.6 14.6 48 24 48z"/></svg>`
const gIcon = () => {
  const icon = document.createElement('img')
  icon.className = 'g-icon'
  icon.alt = ''
  icon.src = 'data:image/svg+xml,' + encodeURIComponent(gSvg)
  return icon
}

export function setupAccount(label, error, onUser, confirmSignOut) {
  const show = () => {
    const user = account?.currentUser
    label(button, user ? 'Sign out' : 'Sign in with Google')
    button.prepend(gIcon())
    button.title = user ? `Signed in as ${user.displayName || user.email}. Your stats are saved.` : 'Sign in to claim your player name'
    onUser(user || null)
  }
  const ready = (async () => {
    if (!window.isSecureContext) {
      button.hidden = true
      return
    }
    const [app, auth, config] = await Promise.all([
      import(sdk + 'firebase-app.js'), import(sdk + 'firebase-auth.js'),
      fetch('/src/common/firebase-config.json').then(r => r.json())
    ])
    authApi = auth
    account = auth.getAuth(app.initializeApp(config))
    await account.authStateReady()
    show()
    auth.onAuthStateChanged(account, show)
    setInterval(() => {
      if (account.currentUser) fetch('/account/keepalive', { cache: 'no-store' }).catch(() => {})
    }, 30 * 60 * 1000)
  })().catch(() => { account = null })
  show()
  button.addEventListener('click', async () => {
    if (pending) return
    if (account?.currentUser && !(await confirmSignOut())) return
    pending = true
    button.disabled = true
    try {
      await ready
      if (!account) throw new Error()
      if (account.currentUser) await authApi.signOut(account)
      else await authApi.signInWithPopup(account, new authApi.GoogleAuthProvider())
    } catch (e) {
      if (e.code !== 'auth/popup-closed-by-user') error('Google sign-in unavailable. Try again or join as a guest.')
    } finally {
      pending = false
      button.disabled = false
    }
  })
  return async (forceRefresh = false) => {
    await ready
    const user = account?.currentUser
    if (!user && pending) throw new Error('Finish signing in before joining.')
    if (!user) return { uid: null }
    try {
      return { uid: user.uid, idToken: await user.getIdToken(forceRefresh) }
    } catch {
      throw new Error('Your Google session needs to be refreshed. Sign out and sign in again.')
    }
  }
}
