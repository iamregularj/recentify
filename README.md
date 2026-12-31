# Recentify

[![English](https://img.shields.io/badge/English-e04a1b)](README.md) [![한국어](https://img.shields.io/badge/%ED%95%9C%EA%B5%AD%EC%96%B4-8c877d)](README.ko.md) [![日本語](https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-8c877d)](README.ja.md)

A macOS tool: pick your folders, and the file you just saved goes into your prompt with one hotkey.

[![Download for macOS](https://img.shields.io/badge/Download%20for%20macOS-161614?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/iamregularj/recentify/releases/latest/download/Recentify.dmg) [![Website & demo](https://img.shields.io/badge/Website%20%26%20demo-e04a1b?style=for-the-badge)](https://iamregularj.github.io/recentify/)

Choose the folders to watch: Downloads, Desktop, a project folder. Press `⌥R` to see their most recent files in one list, then `↩` to put one where you were typing. It works with coding agents like Claude Code and Codex, and in any app you can type in.

- **You choose the folders.** Add as many as you like (a project, your downloads, the folder your agents write to), include subfolders, and exclude ones like `node_modules`. Folders can be split into up to 9 groups.
- **It lands the way the app expects.** A path in a terminal; an attached file in a messenger, mail or chat app.
- **Several files at once.** Mark them with `tab` and insert them together.
- **Your clipboard is kept.** Whatever you had copied is restored after inserting.
- **Local only.** No network, no changes to your files, and it never sends a prompt for you.

## Install

1. Download [Recentify.dmg](https://github.com/iamregularj/recentify/releases/latest/download/Recentify.dmg) and open it.
2. Drag Recentify into Applications and launch it.
3. On first launch macOS asks for the **Accessibility** permission. Click **Open System Settings** and switch Recentify on.

Without that permission `↩` cannot insert; copying with `⌘C` still works. Needs an Apple Silicon Mac; checked on macOS 26.

## Keys

| Key | Action |
|---|---|
| `⌥R` | Open the popup |
| Type | Search by file name |
| `↩` | Insert where you were typing |
| `tab` | Mark a file (to insert several) |
| `⌘1` – `⌘9` | Switch folder group |
| `⌘C` | Copy as a file (`⌘⇧C` copies only the path text) |
| `⌘↩` | Open the file |
| `⌘R` | Reveal in Finder |
| `⌘T` | Change the sort order |
| `⌘,` | Settings |

Every key can be changed in Settings, where you also set the watched folders, folder groups, sort order and language (English, 한국어, 日本語). Folders can be changed from the command line too.

```sh
recentify folders add ~/dev/my-project
```

## Build from source

You need [Rust](https://rustup.rs).

```sh
git clone https://github.com/iamregularj/recentify.git
cd recentify
./scripts/dev-build.sh
open target/Recentify.app
```

## License

[MIT](LICENSE)
