# UnlizardX

Use the 2026 Steam Controller as an Xbox controller when Steam isn't running.

UnlizardX sits in the Windows system tray and needs no setup:

- **Steam closed:** it turns off the controller's built-in keyboard and mouse
  emulation ("lizard mode") and presents each connected controller as an Xbox 360
  controller.
- **Steam open:** it steps aside and leaves the controller to Steam.

## Install

Requires 64-bit Windows 10 or 11.

1. Download and run `UnlizardX-Setup-<version>.exe` from the Releases page.
2. Turn on your controller. The tray dot turns green when it's ready.

The installer adds the [ViGEmBus](https://github.com/nefarius/ViGEmBus) driver if
you don't already have it. The app isn't code-signed, so Windows SmartScreen may
warn you when you run the installer.

To uninstall, use Windows Settings > Apps. ViGEmBus is left in place because other
controller apps may use it; you can remove it from the same list.

## Tray icon

| Dot | Meaning |
|---|---|
| Green | Active |
| Gray | Waiting for a controller |
| Amber | Steam is running, so UnlizardX has stepped aside |
| Red | ViGEmBus driver not found |

## Limitations

- No rumble yet.
- The trackpads, gyro, back buttons and Quick Access button do nothing, as an Xbox
  360 controller has no equivalent.
- Tested with the wireless puck. Wired and Bluetooth connections should work but
  haven't been tested.
- The original 2015 Steam Controller isn't supported.

## Build

Requires [Rust](https://rustup.rs) and Inno Setup 6
(`winget install JRSoftware.InnoSetup`).

```powershell
cargo test
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

The installer is written to `dist\`. To build only the app, run
`cargo build --release`.

## License

[MIT](LICENSE). The installer bundles ViGEmBus, which is licensed under
[BSD-3-Clause](installer/ViGEmBus-LICENSE.txt). Protocol details come from
[SDL](https://github.com/libsdl-org/SDL).

Not affiliated with Valve or Microsoft.
