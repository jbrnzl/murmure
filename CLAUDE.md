# Murmure

Two builds exist. An agent works only in the dev build.

| | Dev build | Personal build |
|---|---|---|
| Made by | `scripts/dev-app.sh` | `scripts/install.sh`, run by the owner |
| App | `target/debug/Murmure Dev.app` (`dev.murmure.app`) | `/Applications/Murmure.app` (`app.murmure.Murmure`) |
| Account | test accounts on the local Synapse | the owner's real Matrix account |
| Data dir and keychain service | `murmure-dev`, `dev.murmure.app` | `murmure`, `app.murmure.Murmure` |

## Running and testing

Start the server with `scripts/dev-synapse.sh up`, then `scripts/dev-app.sh [alice|bob|carol]` builds the dev app and opens it signed in. Run, drive and screenshot that app only.

## The personal build is off limits

It holds a real account, so every step that touches it belongs to the owner. Never:

- run `scripts/install.sh`, or build or run with `--features prod` (`cargo check` and `cargo clippy --features prod` are fine: they produce no binary);
- launch, capture, control or request access to `/Applications/Murmure.app`;
- read, copy, change or delete the `murmure` data directory or the `app.murmure.Murmure` keychain items.

When a task seems to need the personal build, stop and hand that step to the owner.

## Keeping the two apart

Three properties make the separation hold; changing any of them needs the owner's explicit agreement:

- the dev build signs in only to a homeserver on this machine (`build_client` in `src/matrix/session.rs`);
- secrets live only in the system keychain, under a service named after the build;
- the local store is encrypted with a key kept in that keychain.
