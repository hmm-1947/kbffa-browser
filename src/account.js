const sdk = 'https://www.gstatic.com/firebasejs/11.10.0/'
let account
let authApi
let pending = false
const button = document.getElementById('googleAccount')

export function setupAccount(label, error, onUser, confirmSignOut) {
  const show = () => {
    const user = account?.currentUser
    label(button, user ? 'Sign out' : 'Sign in with Google')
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
      fetch('/src/firebase-config.json').then(r => r.json())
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
