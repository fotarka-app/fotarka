# Fotarka for iPhone and iPad (experiment)

Sends photos, videos and other files to Fotarka on a computer, over your own network. It needs iOS or iPadOS 16 or later, and Fotarka 1.19.0 or later on the computer (1.20.0 to choose folders there). How it is used is in the [guide](../docs/guide.md#receive-from-an-iphone-or-ipad).

| Folder | What it contains |
|---|---|
| `Core` | The connection, the choice of what is packed on the phone, and the sending. Works without a screen, so it can be tested on a Mac |
| `App` | The screens, in SwiftUI, and the photo library. `Try.swift` is only in the version for the tests |
| `Check` | A program for the Mac that tests `Core` |
| `../source/engine/phone` | The engine as a library that Swift can call |

## Build it

You need a Mac with Xcode 26, Rust and Python with Pillow:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
sh phone/build.sh ipa        # dist/phone/fotarka-VERSION.ipa, not signed
sh phone/build.sh simulator  # the app for simulated devices
```

There is no Xcode project: `build.sh` compiles the files directly, and `bundle.py` adds the icons and `Info.plist`.

## Sign it

An iPhone only runs apps that are signed. Sign the `.ipa` with your own Apple developer account, for example with Sideloadly or AltStore, or with `codesign` and a provisioning profile on a Mac. The app needs no special permissions in the profile, and it works with another bundle identifier.

On iOS 26 and later, a transfer can go on when another app is open. This needs the identifier in `BGTaskSchedulerPermittedIdentifiers` to begin with the bundle identifier. If your signing program changes the bundle identifier, the app still works, but it has to stay open during a transfer.

## Test it

```sh
sh phone/build.sh check
python tests/phone_app.py dist/phone/check      # the connection and the sending, with the real receiving side, and with failures
python tests/phone_simulator.py dist/phone/iphonesimulator/Payload/Fotarka.app pictures "iPhone 17"
```
