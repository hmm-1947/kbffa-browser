# Run KBFFA

From the project root, start the Rust server:

```powershell
cargo run --release --manifest-path server-rs/Cargo.toml
```

Open http://localhost:3000. Rust serves the HTML, CSS, JavaScript, game assets and multiplayer WebSocket. Refresh the browser after frontend edits. The browser loads its Three.js modules from public/vendor/three.

The local server verifies Google sign-in through Firebase and stores names and leaderboard stats by account in `data/accounts.json`. Set `GOOGLE_APPLICATION_CREDENTIALS` or opt into your authenticated Firebase CLI with `KBFFA_LOCAL_FIREBASE_CLI=1` to use Firestore locally. Vercel uses Firestore.

The optional scripts in scripts/ are offline asset maintenance utilities. Running the game uses the existing assets.
