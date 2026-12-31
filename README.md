<p align="center"><img src="assets/side.png" alt="flipflop" width="360"></p>

# flipflop

Rust peer-to-peer app (desktop and Android) with a [Freya](https://freyaui.dev) UI. Peers connect with [iroh](https://iroh.computer).

- **LAN**: devices announce over mDNS (service `_flipflop._udp`) with their name; they appear under *Nearby*.
- **QR**: *Add by QR* shows your ticket as a QR code and scans others' (webcam on desktop, system scanner on Android). Tickets can also be pasted.
- **BLE discovery**: every device advertises a GATT service whose characteristic holds `{name, ticket}` and scans for it, so peers learn each other's full endpoint id and name.
- **BLE transport**: [`iroh-ble-transport`](https://crates.io/crates/iroh-ble-transport) adds Bluetooth LE as an iroh network path next to IP and relay, so connections and chat can run over Bluetooth when there is no network. It only advertises a 12-byte key prefix, which is why discovery above is kept. It is experimental. On Android the transport is added when the endpoint is bound, so the Bluetooth permission is requested at start-up; if it is denied the transport stays off until the next launch.
- **Name**: generated as `<hostname or model> (<os>)`, editable in the UI, persisted.

## Contacts and groups

- **Contacts**: every peer you connect to (or that connects to you) is saved with its public key and name. Saved contacts reconnect automatically, with backoff, and immediately when they show up on the LAN or over BLE. You can rename them locally (the peer's own name stays visible, dimmed) or remove them. A removed contact that keeps dialing you is still accepted but is not saved again; connecting to them yourself saves them again.
- **Pairing**: press Pair on a peer (scanning or pasting someone's code pairs automatically). That gives you an implied group with the peer, with an id derived from both device ids. It is not listed with the groups: it is that peer's page, reached from the Peers menu. Until the peer pairs back, what you put there is queued on your device; once both of you have paired, it is delivered and the page is shared. From there you can invite the peer to any of your groups. Unpairing removes it on both sides.
- **Home**: per group, what is new since you last looked (files and texts from others, scratchpad changes, new members), plus what is moving or queued (downloads, uploads, files being prepared), each opening its group's files. Opening a group marks it as seen; `flipflop home` shows the same.
- **Groups**: create a group, then invite contacts. Each gets an invite and must accept. If they are offline, the invite is sent when they next connect. Declining is remembered per `(inviter, group)`: repeat invites for that pair are not shown, invites from other peers or to other groups still are. Default group names are two-word verses (e.g. "pale moon") generated from the group's random id; any member can rename the group, and everybody sees the new name.
- Members learn about each other through the group's document and connect directly, so a group works even if two members were never introduced.

## What a group does

Each group has one [Automerge](https://automerge.org) document (`src/groupdoc.rs`) that members sync over their iroh connections (`src/core/sharing.rs`). It holds the member list, the file offers, the texts, the scratchpad, the group's tabs and the apps' data. Documents live in `groups/<id>.am` next to `state.json`.

- **Files**: an offer is an entry in the document (name, size, blake3 hash, who offered it, who has downloaded it). The bytes stay on the offerer's device and are sent straight to whoever downloads them, verified against the hash; the offerer sees a progress bar per receiver. A file with the same name and bytes as one on offer in the group is refused, unless the only ones who have it are offline. Per group, on each device:
  - *Download every file automatically* (default **on**): new offers are fetched as soon as the offerer is reachable, one at a time. Turn it off to get a Download button instead.
  - Whatever that setting says, a download can be cancelled, which puts the file on hold on this device: what arrived is thrown away, and it is not fetched again until you press Download. A download cut off by a lost connection or the app closing keeps what arrived and continues from there on the next attempt.
  - *Stop sharing a file once everybody has it* (default **off**, **on** in an implied group): applies to the files you offer. You can always stop sharing a file by hand.
  - On Android there are three pickers: any file, photos and videos, and installed apps (the app's APK). Downloads end up in `Download/flipflop`. The app keeps a foreground service (with a low-priority notification) from the moment it is opened, so it can stay connected and receive a transfer while out of sight; the service holds the CPU and Wi-Fi awake while files actually move. Android 12+ cannot start that service from the background, which is why it has to be running before the app leaves the screen.
- **Texts**: not a chat, a feed of pasted links, codes and snippets, each labelled with the name of the device that sent it. Links get an Open button; everything has Copy; you can delete your own.
- **Scratchpad**: one big plain-text document everybody can edit; concurrent edits merge, and your cursor stays put when someone else edits.
- **Music** (a tab that is off until someone turns it on): songs (mp3, m4a, aac, ogg, opus, flac, wav) offered to be played, not downloaded. They live apart from the files in the group's document, so apps from before the tab never see them. A folder (desktop only) is offered as one album: it travels as a folder does, its listing then its files' bytes, and the offer lists its songs with where each starts in that stream, so a song of it is played as a range of the album. Its card plays it from the start (the rest next), queues it all, or unfolds into its songs. Each one has a play/pause button and a **+** that adds it to this device's queue, shown at the bottom of the tab only while something plays or waits: folded to what plays, and unfolded with a click into the queue, where songs are reordered by dragging, taken out, or all cleared. One song plays at a time in the whole app; when it ends, the queue's next one starts. The queue lives with the node, not the UI, so on Android it goes on with the screen off: Android's own player plays in a foreground service, with a notification and lock screen controls. On the desktop the player is [libmpv](https://mpv.io), loaded when something is first played (install mpv; without it the tab still lists and offers songs). Either way the player gets songs from a server on `127.0.0.1` (`src/core/music.rs`) that answers each request, ranges included, from our own file or with a download from the offerer that starts at the requested byte, so seeking works and nothing is kept. Guests play them in the browser's own player: the guest server answers `play/<song>` the same way, and from anywhere the page's service worker makes those requests over iroh.
- **Tabs**: Files, Texts, Scratchpad and Music, plus one per app. Which ones show is part of the document, so it is the same for every member, and anyone can switch them in the group's settings.
- **Apps**: a WebAssembly file added from the group's settings becomes a tab: the app is asked (`ff_get_params`) what to ask the user, a form shows those questions, and the answers are kept in the tab and given to every device's app when it starts. The app names its own tab with the `name` of a `metadata` message (until it does, the tab is the file's name and the start of its hash). Any member can delete an app from the settings, for everyone. Every member's device fetches it while its tab is on (whatever the download settings; it is not listed with the files), keeps it in `apps/<hash>.wasm` and serves it to the others. The runtime (`src/apps.rs`) gives each app its own section of the document, read and written by path in CBOR, and tells it what changed as patches. The app is a [hypereffect](https://hypereffect.dev) server: its messages are drawn with Freya in `app/src/hyper.rs` (over the `hypereffect` crate's client and CEL), and the user's actions go back to the wasm. Prototypes (checklists, expenses, polls, availability, calendar) built with the `vtree` module, and a harness that drives them and checks two peers converge, are in `examples/miniapps` (`just miniapps`, `just miniapp-sync`).

## Guest links

A guest link is a group that anyone with a browser joins, no app needed (*Groups → Guest link*, or `flipflop guest new`). It is an ordinary group with its own document, plus a secret token. Each link comes as two addresses:

- **Same network**: `http://<lan ip>:53530/<token>/`, served by the app itself (a small HTTP server that only runs while a guest link exists). Needs no internet. The page syncs the document over a WebSocket to that server.
- **Anywhere**: `https://flipflop.name/guest/v<app version>/#t=<token>&e=<our endpoint id>&r=<our home relay>`. The same page, with iroh running in the browser (wasm): it dials us through our home relay and syncs the document over an iroh stream. The fragment never leaves the browser.

Whoever opens a link is a member of the group, named after where they come from, such as `beautiful-iguana` (a hash of their iroh key, kept in the browser, or of their LAN address). The page has a copy of the group's Automerge document, so it does what the apps do: download the files on offer (a folder comes as a `.zip` of what it holds), upload a file (only if you allowed it when making the link, switchable any time), write and read texts, edit the scratchpad, and play the music tab's songs. Uploads are saved under `<downloads>/Guests` and offered to the group in the guest's name. You can make as many links as you like; closing one disconnects its guests and deletes its group.

Anyone with a link can read and change everything in the group's document, so keep guest groups for guests, and share a link as you would the files in it.

The page is `src/core/guest/page.html`; its engine is `web/`, a wasm crate that compiles the very `src/groupdoc.rs` the app uses (plus iroh, for the full build). `just web` rebuilds it: the full page (`web/dist`; `.github/workflows/pages.yml` publishes it to GitHub Pages once per release at `/guest/v<version>/`, so a link always opens the page that matches the app that made it, and old links keep working) and the build without iroh that the app embeds for the LAN (`src/core/guest/assets`, committed, so rebuild and commit it when `groupdoc.rs` or `web/` change).

## CLI

`flipflop` (clap) does everything the GUI does. Each command starts a node with the identity in `--dir` (default `~/.local/share/flipflop`, the same as the GUI, so both are the same device), waits for the peers it needs, does its job and gives the change a moment to sync. Only one process runs a node on a `--dir`. If the GUI (or a `serve`) already has it, the CLI checks the lock, finds the Unix socket (`ipc.sock` in the dir; a named pipe on Windows, untested) and sends the command there; the GUI runs it and the output comes back. Relative file paths are resolved in the CLI's working directory. `--downloads` is ignored in that case. Give one of them its own `FLIPFLOP_DIR` to keep two identities. `serve` keeps a node running (downloading, serving files) so offers stay available. `flipflop gui` (or `flipflop open`) starts the desktop app on the same `--dir`: `flipflop-gui` from `PATH` or next to `flipflop`, else the installed app (`/opt/flipflop`, `/Applications/flipflop.app`, on Windows the folder the installer recorded, its default ones, or the zip's `%LOCALAPPDATA%\flipflop`, then the Flatpak). The Linux packages put `flipflop-gui` in `/usr/bin`; the portable folder has it in `bin/` (`ln -s /opt/flipflop/bin/flipflop-gui ~/.local/bin/` puts it in `PATH` without taking the `flipflop` name), and so does the macOS app (`flipflop.app/Contents/MacOS/flipflop-gui`).

    flipflop id                                  # id, name, ticket
    flipflop peers                               # nearby peers and contacts
    flipflop connect <ticket>
    flipflop group new | list | show G | invite G PEER | accept G | decline G | rename G NAME | leave G
    flipflop group settings G --auto-download false --auto-stop true
    flipflop guest new [--uploads] [--name N]    # prints both addresses (while `serve` runs)
    flipflop guest list | show G | uploads G true|false | close G
    flipflop file offer G ./photo.jpg            # stays online until everyone has it (or --wait)
    flipflop file list G | get G FILE | hold G FILE | stop G FILE
    flipflop text send G "https://example.com" | list [G] [--peek] | delete G ID
    flipflop pad show G | set G TEXT | append G TEXT
    flipflop serve                               # run until Ctrl-C
    flipflop gui                                 # open the desktop app

`G`, `PEER` and `FILE` can be an id prefix or part of a name. `--wait SECS` bounds how long a command waits for peers. For other programs, `--json` makes `id`, `peers`, `group list` (paired peers included, those with a `peer`), `text list` and `text send` print JSON, `--no-start` only asks a flipflop that is already running (exit status 3 if there is none), and `text list --peek` doesn't mark the texts as seen. `FLIPFLOP_DIR` and `FLIPFLOP_DOWNLOADS` set the directories.

## Layout

Everything is Rust. The core, networking and CLI are the `flipflop` crate (`src/`). The UI is the `flipflop-app`
crate (`app/`), in [Freya](https://freyaui.dev): it builds the desktop app (`flipflop-gui`) and, as
`libflipflop_app`, the Android app. It runs the core in the same process and reads what it reports as plain Rust
values (`app/src/model.rs`), calling the core directly for everything it does. `android/` is the Android shell: a
Java `NativeActivity` for what only Android can do (permissions, pickers, shares, the foreground service, Bluetooth
LE), packaged by Gradle, which builds the Rust library itself (`cargo-ndk`). blew's Android Bluetooth layer ships as
Kotlin sources inside the crate, so that build still compiles some Kotlin.

## Install

Grab the file for your system from the [latest release](https://github.com/andunieee/flipflop/releases/latest), or use the commands below, which all download the latest one.

<details>
<summary>Linux</summary>

**Flatpak** (any distro), `.flatpak`, installs it for your user. It keeps its identity in `~/.local/share/flipflop`, like the command line client, and `flipflop gui` finds it:
```
curl -fL "$(curl -s https://api.github.com/repos/andunieee/flipflop/releases/latest | grep -o 'https://[^"]*\.flatpak')" -o /tmp/flipflop.flatpak && flatpak install --user -y /tmp/flipflop.flatpak
```

**Debian / Ubuntu**, `.deb`:
```
curl -fL "$(curl -s https://api.github.com/repos/andunieee/flipflop/releases/latest | grep -o 'https://[^"]*\.deb')" -o /tmp/flipflop.deb && sudo apt install /tmp/flipflop.deb
```

**Fedora / openSUSE**, `.rpm`:
```
curl -fL "$(curl -s https://api.github.com/repos/andunieee/flipflop/releases/latest | grep -o 'https://[^"]*\.rpm')" -o /tmp/flipflop.rpm && sudo dnf install /tmp/flipflop.rpm
```

**Arch**, `.pkg.tar.zst`:
```
curl -fL "$(curl -s https://api.github.com/repos/andunieee/flipflop/releases/latest | grep -o 'https://[^"]*\.pkg\.tar\.zst"' | tr -d '"')" -o /tmp/flipflop.pkg.tar.zst && sudo pacman -U /tmp/flipflop.pkg.tar.zst
```

**naml** (any distro), with [naml](https://andunieee.github.io/naml/) installed: it installs the AppImage for your user, adds flipflop to the application menu and keeps it up to date (`naml update`):
```
naml install github.com/andunieee/flipflop
```

**AppImage**, saves it to `~/.local/bin` and runs it with `--install-desktop-entry`, which adds flipflop to the application menu for your user:
```
mkdir -p ~/.local/bin && curl -fL "$(curl -s https://api.github.com/repos/andunieee/flipflop/releases/latest | grep -o 'https://[^"]*\.AppImage')" -o ~/.local/bin/flipflop.AppImage && chmod +x ~/.local/bin/flipflop.AppImage && ~/.local/bin/flipflop.AppImage --install-desktop-entry
```
It needs FUSE (otherwise run it with `--appimage-extract-and-run`).

**Portable** (`.tar.gz`), unpacks it to `~/.local/lib/flipflop`, puts `flipflop-gui` in `~/.local/bin` and adds it to the menu with the same flag:
```
mkdir -p ~/.local/lib ~/.local/bin && curl -fL "$(curl -s https://api.github.com/repos/andunieee/flipflop/releases/latest | grep -o 'https://[^"]*linux-x86_64[^"]*\.tar\.gz')" | tar -xz -C ~/.local/lib && ln -sf ~/.local/lib/flipflop/bin/flipflop-gui ~/.local/bin/ && ~/.local/bin/flipflop-gui --install-desktop-entry
```

Bluetooth needs BlueZ (`bluetoothd`) and libdbus.
</details>

<details>
<summary>Windows</summary>

**Manually**: download the `windows-x64-setup-` `.exe` from the [releases page](https://github.com/andunieee/flipflop/releases) and run it. It asks whether to install for you only (no admin rights) or for everybody, where to, and whether to add a desktop shortcut; it adds a Start menu entry and an uninstaller, and offers to start the app when done. It replaces an install from the older `.msi`.

**PowerShell**, does the same: downloads the installer and runs it. Works from PowerShell 3 (Windows 7 with WMF 3+) on; the first line turns on TLS 1.2, which GitHub requires and older Windows doesn't use by default.
```
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072
$r = Invoke-RestMethod -UseBasicParsing https://api.github.com/repos/andunieee/flipflop/releases/latest
$u = [string]($r.assets | ForEach-Object { $_.browser_download_url } | Where-Object { $_ -match 'windows-x64-setup-v.*\.exe$' } | Select-Object -First 1)
$f = Join-Path $env:TEMP 'flipflop-setup.exe'
Invoke-WebRequest -UseBasicParsing -Uri $u -OutFile $f
Start-Process $f
```

**No installer** (PowerShell): downloads the `.zip` and unzips it to `%LOCALAPPDATA%\flipflop` (where `flipflop gui` looks for it). No Start menu entry. Without `Expand-Archive` (before PowerShell 5) it unzips with the Windows shell.
```
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072
$r = Invoke-RestMethod -UseBasicParsing https://api.github.com/repos/andunieee/flipflop/releases/latest
$u = [string]($r.assets | ForEach-Object { $_.browser_download_url } | Where-Object { $_ -match 'windows-x64-v.*\.zip$' } | Select-Object -First 1)
$f = Join-Path $env:TEMP 'flipflop.zip'
Invoke-WebRequest -UseBasicParsing -Uri $u -OutFile $f
if (Get-Command Expand-Archive -ErrorAction SilentlyContinue) {
    Expand-Archive -Force -Path $f -DestinationPath $env:LOCALAPPDATA
} else {
    $sh = New-Object -ComObject Shell.Application
    $sh.Namespace($env:LOCALAPPDATA).CopyHere($sh.Namespace($f).Items(), 0x14)
}
& (Join-Path $env:LOCALAPPDATA 'flipflop\flipflop.exe')
```

The app is unsigned, so SmartScreen shows "Windows protected your PC": More info → Run anyway.
</details>

<details>
<summary>macOS</summary>

Apple Silicon only, and the app is unsigned.

**Manually**: open the `macos-arm64` `.dmg` and drag flipflop to Applications. On first launch right-click it and choose Open, or run `xattr -dr com.apple.quarantine /Applications/flipflop.app`.

**One-liner** (Terminal), copies the app out of the `.dmg` into `/Applications` (a download made with `curl` is not quarantined, so it opens straight away):
```
curl -fL "$(curl -s https://api.github.com/repos/andunieee/flipflop/releases/latest | grep -o 'https://[^"]*\.dmg')" -o /tmp/flipflop.dmg && hdiutil attach -nobrowse -mountpoint /tmp/flipflop-dmg /tmp/flipflop.dmg && ditto /tmp/flipflop-dmg/flipflop.app /Applications/flipflop.app; hdiutil detach /tmp/flipflop-dmg
```
</details>

<details>
<summary>Android</summary>

Android 8+.

**Zapstore**: install [Zapstore](https://zapstore.dev) and get [flipflop there](https://zapstore.dev/apps/dev.flipflop.app). It keeps the app up to date.

**Manually**: download the `.apk`, open it and allow installing from this source.

**With adb**, on a phone connected over `adb`:
```
curl -fL "$(curl -s https://api.github.com/repos/andunieee/flipflop/releases/latest | grep -o 'https://[^"]*\.apk')" -o /tmp/flipflop.apk && adb install /tmp/flipflop.apk
```
</details>

## Building the packages

`.github/workflows/release.yml` builds all of these when a `v*` tag is pushed (the tag is the version of the app and of every package: nothing else holds it, see `build.rs` and `packaging/version.sh`). To build one yourself, you must be on the target OS; the scripts in `packaging/` build the release `flipflop-gui` and package it. Everything needs Rust and the usual [Run](#run) requirements. Packages end up in `dist/`.

| Package | Run on | Command | Also needs |
| --- | --- | --- | --- |
| `.deb` | Linux | `just deb` | `dpkg-deb` |
| `.rpm` | Linux | `just rpm` | `rpmbuild` (`rpm` / `rpm-build`) |
| `.AppImage` | Linux | `just appimage` | `curl` (fetches appimagetool), FUSE or `APPIMAGE_EXTRACT_AND_RUN=1` |
| `.flatpak` | Linux | `just flatpak` | `flatpak-builder` (fetches the freedesktop 25.08 runtime from flathub) |
| `.pkg.tar.zst` | Arch | `just arch` | what `.deb` needs, `makepkg` |
| portable folder / `.tar.gz` | Linux | `just portable` (→ `dist/stage/portable`) | |
| setup `.exe`, portable folder | Windows | `just setup` | [Inno Setup 6](https://jrsoftware.org/isinfo.php) |
| `.dmg` | macOS | `just dmg` | Xcode command line tools |
| `.apk` | any | `just apk` (→ `android/app/build/outputs/apk/release`) | a JDK 17+, cargo-ndk, NDK 27, Android SDK 35 (see [Run](#run)) |

Linux also needs development headers to compile the app (`libdbus-1-dev libv4l-dev libclang-dev libwayland-dev libfontconfig1-dev libfreetype-dev libgl-dev libegl-dev` on Debian).

Android release APKs are signed with the debug key unless a release key is configured. Local builds read `android/keystore.properties` (gitignored; keys `storeFile`, `storePassword`, `keyAlias`, `keyPassword`), or the shared `~/android-release/signing.properties` when that file is absent. Set `ANDROID_SIGNING_PROPERTIES` to use another path, or use the environment variables below. This is what makes `just apk` sign with the stable key without exporting anything.

Alternatively, and in CI, set `ANDROID_KEYSTORE` (path to a `.jks`), `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and optionally `ANDROID_KEY_PASSWORD` as environment variables or gradle properties; these win over the properties file. The `release.yml` workflow reads them from the `ANDROID_KEYSTORE_BASE64` (base64 of the `.jks`), `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD` secrets. Only set `ANDROID_KEY_PASSWORD` if the keystore really has a separate key password: modern `keytool` creates PKCS12 keystores, which use the store password for the key too, so a differing (or blank) `ANDROID_KEY_PASSWORD` makes the build fail with `Given final block not properly padded`. Without `ANDROID_KEY_ALIAS` the alias is `flipflop`; create a keystore with `keytool -genkeypair -v -keystore flipflop.jks -alias flipflop -keyalg RSA -keysize 2048 -validity 10000`. The older `FLIPFLOP_KEYSTORE*` names still work. Use one key for good: Android refuses to update an app signed with a different one.

The Flatpak is not built from source: it wraps the portable app in the freedesktop runtime (`packaging/flatpak`), since cargo would need every dependency vendored to build offline in flatpak-builder. The Arch package is the `.deb` repackaged by `packaging/aur/pkgbuild.sh`, which is also the PKGBUILD the AUR gets. The AppImage and the portable app take `--install-desktop-entry`, which writes `dev.flipflop.app.desktop` and the icons to `~/.local/share` with `Exec` pointing at the AppImage (or `flipflop-gui`).

### Publishing

After the GitHub release the workflow publishes to two stores. Each job only warns and skips while its secret is missing:

- **AUR** (`flipflop-bin`): `AUR_SSH_PRIVATE_KEY`, the private half of an SSH key added to your [AUR account](https://aur.archlinux.org/account). The first push creates the package.
- **Zapstore** (`zapstore.yaml`): `ZAPSTORE_OWNER_NSEC`, the `nsec` (or a `bunker://` URL) of the Nostr key that owns the listing (`ZAPSTORE_SIGN_WITH` is still accepted). The publish step (`packaging/zapstore`) signs the NIP-C1 certificate proof with the release keystore, so the Android keystore secrets above must be set before the first release: a debug-signed `.apk` cannot be published.
- The Arch `.pkg.tar.zst` on the release is signed when `GPG_PRIVATE_KEY` (base64 of `gpg --export-secret-keys`) and `GPG_KEY_ID` are set.

On macOS and Windows the packages are not code-signed or notarized. To do so, `codesign` and `notarytool` `dist/flipflop.app` in `packaging/macos/dmg.sh` before the `.dmg` is made, and sign `flipflop.exe` and the setup `.exe` with `signtool` in `packaging/windows/setup.ps1` (Inno Setup's `SignTool` directive signs the installer and its uninstaller).

### Icons

Every icon comes from `assets/top.png` and is committed: the Linux hicolor PNGs (`packaging/icons`), `packaging/windows/flipflop.ico`, `packaging/macos/flipflop.icns`, the Android launcher icons (`android/app/src/main/res`, adaptive) and the logo in the app (`app/icons/logo.png`) and on the guest page. After changing the artwork run `packaging/icons.sh` (needs ImageMagick 7 and Python 3). `assets/side.png` is the banner above. The `.desktop` file and AppStream metadata for Linux are in `packaging/linux/`.

## Run

    just desktop                   # desktop GUI (FLIPFLOP_DIR=... for a separate identity; a window narrower than 700 shows the phone layout, FLIPFLOP_PHONE_LAYOUT=1 forces it)
    just android                   # APK; `just install` to put it on a device
    cargo run --bin flipflop -- --help
    just web                       # rebuild the guest page's wasm (see Guest links)
    cargo test                     # unit tests + multi-node integration tests
    just snapshots                 # render the app's pages to PNGs, headless, over a throwaway node

Android needs cargo-ndk (`cargo install cargo-ndk`), NDK 27, an Android SDK with platform 35 (`android/local.properties`: `sdk.dir=...`) and a JDK 17+ for Gradle.

Linux BLE needs BlueZ (`bluetoothd`) and libdbus.

## License

[AGPL-3.0-or-later](LICENSE), inherited from `iroh-ble-transport` and `blew`.
