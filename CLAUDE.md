# Murmure

Two builds exist. An agent works only in the dev build.

| | Dev build | Personal build |
|---|---|---|
| Made by | `scripts/dev-app.sh` | `scripts/install.sh`, after each commit |
| App | `target/debug/Murmure Dev.app` (`dev.murmure.app`) | `/Applications/Murmure.app` (`app.murmure.Murmure`) |
| Account | test accounts on the local Synapse | the owner's real Matrix account |
| Data dir and keychain service | `murmure-dev`, `dev.murmure.app` | `murmure`, `app.murmure.Murmure` |

## Running and testing

Start the server with `scripts/dev-synapse.sh up`, then `scripts/dev-app.sh [alice|bob|carol]` builds the dev app and opens it signed in. Run, drive and screenshot that app only. To exercise session verification, `scripts/dev-peer.sh [carol]` runs a trusted second session of a test account that answers verification requests and writes its recovery key to `.dev/recovery-key`.

## Commits and the personal build

The owner wants the personal app to always match the latest commit. Commit finished work without asking, then run `scripts/install.sh`: it replaces the app on disk, and the owner restarts it when they choose.

## The personal build is off limits

It holds a real account. Installing it is the only step an agent takes on it. Never:

- launch, quit, capture, control or request access to `/Applications/Murmure.app`, or run any binary built with `--features prod`;
- read, copy, change or delete the `murmure` data directory or the `app.murmure.Murmure` keychain items.

When a task seems to need more than installing, stop and hand that step to the owner.

## Keeping the two apart

Three properties make the separation hold; changing any of them needs the owner's explicit agreement:

- the dev build signs in only to a homeserver on this machine (`build_client` in `src/matrix/session.rs`);
- secrets live only in the system keychain, under a service named after the build;
- the local store is encrypted with a key kept in that keychain.
