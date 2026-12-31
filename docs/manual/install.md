# Install

The sample app for Windows and Linux can be downloaded from the [releases page](https://github.com/Uan-OpenSource/psa-ce/releases).
PSA Live has no download: [build the package](../building.md) first.
There are two apps, and they can be installed side by side:

| App | For | Data |
|---|---|---|
| PSA Sample | Looking around, with invented data | Its own folder |
| PSA Live | Real work | Your real records |

See [PSA Live and sample data](psa-live.md).

## Windows

No Windows build has been run on Windows yet. Treat the first try as a test.

Run `PSA-Sample_<version>_x64-setup.exe` or `PSA-Live_<version>_x64-setup.exe`. It installs for
your user only, asks for no administrator password, and adds a Start menu shortcut. The
installers are not signed, so expect Windows to warn you.

Removing the app leaves your data, settings and documents where they are.

## Linux

The package is the sample app, `PSA-Sample_<version>_amd64.AppImage`:

```sh
chmod +x PSA-Sample_*_amd64.AppImage
./PSA-Sample_*_amd64.AppImage
```

It has only been started on a test display. Saving or choosing a file in a dialog needs your
desktop's XDG portal, and has not been tried on a real desktop.

There is no Linux package of PSA Live. Build it with `--features live`
([building](../building.md)).

## Next

[First run](first-run.md).
