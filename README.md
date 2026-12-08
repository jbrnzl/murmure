<h1 align="center">Murmure</h1>

<p align="center">A calm Matrix client for the desktop, written in Rust.</p>

<p align="center">
  <a href="https://github.com/jbrnzl/murmure/releases/latest/download/Murmure.dmg">
    <img src="https://img.shields.io/badge/Download_Murmure_for_Mac-111111?style=for-the-badge&logo=apple&logoColor=white" alt="Download Murmure for Mac" height="48">
  </a>
</p>

<p align="center"><sub>For Macs with an Apple chip (M1 or later).</sub></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screens/conversation-dark.png">
    <img src="docs/screens/conversation-light.png" width="860" alt="A group conversation in Murmure, with a picture, reactions and a reply">
  </picture>
</p>

## How to install

1. Click the button above. A file called `Murmure.dmg` appears in your Downloads.
2. Open it and drag Murmure onto the Applications folder next to it.
3. Open Murmure from your Applications and sign in with your Matrix account.

The first time, your Mac may ask whether you want to open an app downloaded from the internet. Click **Open**: Murmure is signed and checked by Apple.

Murmure does not update itself yet. To get a newer version, download it again from this page.

## What it does

### Conversations

Messages as bubbles, with replies, reactions, edits, formatted text, pictures and files. Read receipts, typing notices and presence show who is around, and a divider marks where you stopped reading.

### Threads

A reply chain opens on its own page, so a side discussion does not drown the conversation.

<p align="center">
  <img src="docs/screens/thread.png" width="860" alt="A thread opened from a message">
</p>

### Everything from the keyboard

`⌘K` finds any conversation, or starts one from a Matrix address.

<p align="center">
  <img src="docs/screens/command.png" width="860" alt="The command layer listing conversations">
</p>

| Shortcut | Action |
|---|---|
| `⌘K` | Find or start a conversation |
| `⌘N` | New conversation |
| `⌘F` | Search in the conversation |
| `⌘I` | Conversation details |
| `⌘S` | Show or hide the sidebar |
| `⌘,` | Settings |

### Reply without leaving what you are doing

A new message shows up in a small floating panel. Hover it to read the conversation and answer from there, or let it fade away.

<p align="center">
  <img src="docs/screens/quick-reply.png" width="340" alt="The floating quick reply panel">
</p>

### And also

- End-to-end encryption, with session verification by emoji or recovery key.
- Spaces, favourites, and a pile that keeps muted conversations out of the way.
- Notifications with a Dock badge, and a choice to hide message text in them.
- Light and dark themes that follow the system.
- Private read receipts and typing notices, if you prefer not to send them.

## Privacy

Your session lives in the system keychain. Messages kept on your computer are stored encrypted, with a key that also stays in the keychain.

## Build from source

You need the Rust toolchain named in `rust-toolchain.toml`.

```bash
cargo build --release --features prod
```

The binary is `target/release/murmure`. Without `--features prod`, you get the development build, which only signs in to a homeserver running on your own machine (see `scripts/dev-synapse.sh`).

Murmure is developed and tested on macOS. The code is meant to run on Windows and Linux too, but those builds are untested.
