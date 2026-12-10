// Guests can still play when Google's SDK is unavailable.
const sdk = 'https://www.gstatic.com/firebasejs/11.10.0/'
let account
let authApi
let pending = false
const button = document.getElementById('googleAccount')

export function setupAccount(label, error, onUser, confirmSignOut) {
  let restored = false
  let previousLogin = false
  try { previousLogin = localStorage.getItem('kbffa_google') === '1' } catch {}
  const show = () => {
    const user = account?.currentUser
    label(button, user ? 'Sign out' : 'Sign in with Google')
    button.title = user ? `Signed in as ${user.displayName || user.email}. Your stats are saved.` : 'Save your stats across games'
    if (restored) {
      try { localStorage.setItem('kbffa_google', user ? '1' : '0') } catch {}
      previousLogin = Boolean(user)
    }
    onUser(user || null)
  }
  const ready = (async () => {
    const [app, auth, config] = await Promise.all([
      import(sdk + 'firebase-app.js'), import(sdk + 'firebase-auth.js'),
      fetch('/src/firebase-config.json').then(r => r.json())
    ])
    authApi = auth
    account = auth.getAuth(app.initializeApp(config))
    await account.authStateReady()
    restored = true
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
  return async () => {
    if (pending) throw new Error('Finish signing in before joining.')
    if (!previousLogin && !account?.currentUser) return { uid: null }
    await ready
    if (!restored && previousLogin) throw new Error('Could not restore Google sign-in.')
    const user = account?.currentUser
    return user ? { uid: user.uid, idToken: await user.getIdToken() } : { uid: null }
  }
}
