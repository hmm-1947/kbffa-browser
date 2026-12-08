# Run KBFFA

From the project root, start the Rust server:

```powershell
cargo run --release --manifest-path server-rs/Cargo.toml
```

Open http://localhost:3000. Rust serves the HTML, CSS, JavaScript, game assets and multiplayer WebSocket. Refresh the browser after frontend edits. The browser loads its Three.js modules from public/vendor/three.

The optional scripts in scripts/ are offline asset maintenance utilities. Running the game uses the existing assets.
