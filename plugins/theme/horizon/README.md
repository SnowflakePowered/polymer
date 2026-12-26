# Horizon theme

Horizon is a componentized SolidJS and Ark UI theme for Polymer's native
Deno/Blitz shell.

```powershell
npm install
npm run build
cargo run --bin polymer-gui -- --theme horizon
```

For live development, use `--theme horizon --debug`; Polymer will start the
theme's Vite server on port 5174.

## Platform shelf

Press Back in the library to open Home and browse systems. Select a system
to filter the library, or choose **All systems** to clear the platform filter.
Press Back on Home to return to the library without changing the filter.

Choose **Settings → Appearance → Cursor style** to switch between Switch 1
and Switch 2 (default). Either cursor works in both light and dark mode.

![Switch 1 cursor on the light platform shelf](screenshots/switch-1-light.png)

![Switch 2 cursor on the dark platform shelf](screenshots/switch-2-dark.png)
