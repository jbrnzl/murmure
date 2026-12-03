#!/usr/bin/env bash
# Local Synapse for development on http://localhost:8008.
# Test accounts: @alice:localhost and @bob:localhost, password below. Never reuse it anywhere.
set -euo pipefail

NAME=murmure-synapse
IMAGE=matrixdotorg/synapse:latest
DATA="$(cd "$(dirname "$0")/.." && pwd)/.dev/synapse"
URL=http://localhost:8008
PASSWORD=murmure-dev-only

up() {
  mkdir -p "$DATA"
  if [ ! -f "$DATA/homeserver.yaml" ]; then
    docker run --rm -v "$DATA:/data" \
      -e SYNAPSE_SERVER_NAME=localhost -e SYNAPSE_REPORT_STATS=no \
      "$IMAGE" generate
    cat >> "$DATA/homeserver.yaml" <<'EOF'

rc_login:
  address: { per_second: 100, burst_count: 100 }
  account: { per_second: 100, burst_count: 100 }
rc_message: { per_second: 100, burst_count: 100 }
EOF
  fi

  docker rm -f "$NAME" >/dev/null 2>&1 || true
  docker run -d --name "$NAME" -v "$DATA:/data" -p 127.0.0.1:8008:8008 "$IMAGE" >/dev/null

  for _ in $(seq 1 60); do
    curl -fs "$URL/health" >/dev/null 2>&1 && break
    sleep 1
  done
  curl -fs "$URL/health" >/dev/null || { echo "Synapse did not start" >&2; exit 1; }

  for user in alice bob carol; do
    docker exec "$NAME" register_new_matrix_user -c /data/homeserver.yaml \
      -u "$user" -p "$PASSWORD" --no-admin "$URL" >/dev/null 2>&1 || true
  done

  if [ ! -f "$DATA/.seeded" ]; then
    seed && touch "$DATA/.seeded"
  fi
  echo "Synapse ready on $URL (alice / bob)"
}

seed() {
  URL="$URL" PASSWORD="$PASSWORD" python3 - <<'EOF'
import base64, hashlib, json, os, struct, subprocess, urllib.request, uuid, zlib

URL, PASSWORD = os.environ["URL"], os.environ["PASSWORD"]

def call(method, path, body=None, token=None):
    request = urllib.request.Request(URL + path, method=method,
        data=json.dumps(body).encode() if body is not None else None)
    request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(request) as response:
        return json.load(response)

def login(user):
    return call("POST", "/_matrix/client/v3/login", {
        "type": "m.login.password",
        "identifier": {"type": "m.id.user", "user": user},
        "password": PASSWORD,
        "initial_device_display_name": "seed",
    })["access_token"]

def event(token, room, kind, content):
    return call("PUT", f"/_matrix/client/v3/rooms/{room}/send/{kind}/{uuid.uuid4()}",
                content, token)["event_id"]

def send(token, room, text, **extra):
    return event(token, room, "m.room.message", {"msgtype": "m.text", "body": text, **extra})

def png(width, height, pixel):
    rows = b"".join(b"\x00" + bytes(channel for x in range(width) for channel in pixel(x, y))
                    for y in range(height))
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))

def upload(token, data, kind="image/png"):
    request = urllib.request.Request(URL + "/_matrix/media/v3/upload", method="POST", data=data)
    request.add_header("Content-Type", kind)
    request.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(request) as response:
        return json.load(response)["content_uri"]

def pictures(room):
    portrait = png(256, 256, lambda x, y: (250 - y // 2, 120 + x // 4, 90 + y // 3))
    call("PUT", "/_matrix/client/v3/profile/@bob:localhost/avatar_url",
         {"avatar_url": upload(bob, portrait)}, bob)
    badge = png(256, 256, lambda x, y: (40, 70 + x // 3, 235 - y // 3) if (x // 64 + y // 64) % 2
                else (30, 50 + x // 4, 190 - y // 4))
    call("PUT", f"/_matrix/client/v3/rooms/{room}/state/m.room.avatar", {"url": upload(alice, badge)}, alice)
    sketch = png(960, 600, lambda x, y: (236, 234, 230) if x < 240 else
                 (255, 255, 255) if 280 < x < 920 and y % 90 > 50 else (246, 246, 248))
    call("PUT", f"/_matrix/client/v3/rooms/{room}/send/m.room.message/{uuid.uuid4()}",
         {"msgtype": "m.image", "body": "sidebar-sketch.png", "url": upload(bob, sketch),
          "info": {"w": 960, "h": 600, "mimetype": "image/png", "size": len(sketch)}}, bob)

def media(room):
    study = png(3000, 2000, lambda x, y: (250, 248, 244) if (x // 250 + y // 250) % 2
                else (228 - y // 20, 234 - x // 30, 244))
    info = {"w": 3000, "h": 2000, "mimetype": "image/png", "size": len(study)}
    event(bob, room, "m.room.message",
          {"msgtype": "m.image", "body": "window-study.png", "url": upload(bob, study), "info": info})
    # An encrypted file in a plain event is decrypted and scaled by the client, with no room keys to set up.
    key, iv = os.urandom(32), os.urandom(8) + bytes(8)
    sealed = subprocess.run(["openssl", "enc", "-aes-256-ctr", "-K", key.hex(), "-iv", iv.hex()],
                            input=study, capture_output=True, check=True).stdout
    unpadded = lambda data, altchars=None: base64.b64encode(data, altchars).decode().rstrip("=")
    event(bob, room, "m.room.message",
          {"msgtype": "m.image", "body": "window-study-sealed.png", "info": info,
           "file": {"v": "v2", "url": upload(bob, sealed, "application/octet-stream"),
                    "key": {"kty": "oct", "alg": "A256CTR", "ext": True,
                            "key_ops": ["encrypt", "decrypt"], "k": unpadded(key, b"-_")},
                    "iv": unpadded(iv), "hashes": {"sha256": unpadded(hashlib.sha256(sealed).digest())}}})
    notes = b"Murmure 0.1\n\n- Open an image in large\n- Save a file\n- Paste or drop to attach\n"
    event(alice, room, "m.room.message",
          {"msgtype": "m.file", "body": "release-notes.txt", "url": upload(alice, notes, "text/plain"),
           "info": {"mimetype": "text/plain", "size": len(notes)}})

def actions(room):
    formatted = send(bob, room,
        "**Markdown** lands with *italic*, ~~strike~~ and `code`: https://spec.matrix.org\n"
        "- lists\n- quotes\n> Calm software is quiet by default.",
        format="org.matrix.custom.html",
        formatted_body="<p><strong>Markdown</strong> lands with <em>italic</em>, <del>strike</del> "
                       "and <code>code</code>: <a href=\"https://spec.matrix.org\">the spec</a></p>"
                       "<ul><li>lists</li><li>quotes</li></ul>"
                       "<blockquote><p>Calm software is quiet by default.</p></blockquote>"
                       "<pre><code class=\"language-rust\">fn main() {\n"
                       "    println!(\"hello\");\n}\n</code></pre>")
    send(alice, room, "Plain links work too: https://matrix.org/docs")
    send(alice, room, "Agreed, shipping it.",
         **{"m.relates_to": {"m.in_reply_to": {"event_id": formatted}}})
    for token, key in [(alice, "👍"), (bob, "👍"), (bob, "🎉")]:
        event(token, room, "m.reaction",
              {"m.relates_to": {"rel_type": "m.annotation", "event_id": formatted, "key": key}})
    typo = send(bob, room, "Teh reply strip sits above the input.")
    send(bob, room, "* The reply strip sits above the input.",
         **{"m.new_content": {"msgtype": "m.text", "body": "The reply strip sits above the input."},
            "m.relates_to": {"rel_type": "m.replace", "event_id": typo}})
    gone = send(bob, room, "Wrong room, sorry.")
    call("PUT", f"/_matrix/client/v3/rooms/{room}/redact/{gone}/{uuid.uuid4()}", {}, bob)
    send(bob, room, "alice: can you check the composer spacing in dark mode?",
         **{"m.mentions": {"user_ids": ["@alice:localhost"]}})

alice, bob = login("alice"), login("bob")

def room(name, topic, direct=False):
    body = {"invite": ["@bob:localhost"], "preset": "trusted_private_chat" if direct else "private_chat"}
    if direct:
        body["is_direct"] = True
    else:
        body.update(name=name, topic=topic)
    room_id = call("POST", "/_matrix/client/v3/createRoom", body, alice)["room_id"]
    call("POST", f"/_matrix/client/v3/rooms/{room_id}/join", {}, bob)
    return room_id

dev = room("murmure-dev", "Building a calm Matrix client in Rust")
for sender, text in [
    (bob, "First pass of the sidebar is in."),
    (bob, "The conversation sits on its own card now."),
    (alice, "Looks great. Does the blur hold up on Windows?"),
    (bob, "It falls back to Mica there."),
    (alice, "Perfect. Next step is the real sync loop."),
]:
    send(sender, dev, text)
pictures(dev)
actions(dev)
media(dev)

crit = room("Design crit", "Weekly review, Thursdays")
send(bob, crit, "Dropping the composer mockups here before the review.")

direct = room(None, None, direct=True)
call("PUT", "/_matrix/client/v3/user/@alice:localhost/account_data/m.direct",
     {"@bob:localhost": [direct]}, alice)
send(bob, direct, "Are you free for a quick call this afternoon?")

carol = login("carol")
call("POST", "/_matrix/client/v3/createRoom", {"name": "Reading club", "topic": "One book a month, no spoilers",
     "preset": "private_chat", "invite": ["@alice:localhost"]}, carol)
call("POST", "/_matrix/client/v3/createRoom",
     {"preset": "trusted_private_chat", "is_direct": True, "invite": ["@alice:localhost"]}, carol)
# Verification is tested with carol's sessions, so the seed leaves none behind.
call("POST", "/_matrix/client/v3/logout", {}, carol)

def space(name, children):
    space_id = call("POST", "/_matrix/client/v3/createRoom",
        {"name": name, "preset": "private_chat", "creation_content": {"type": "m.space"}}, alice)["room_id"]
    for child in children:
        call("PUT", f"/_matrix/client/v3/rooms/{space_id}/state/m.space.child/{child}",
             {"via": ["localhost"]}, alice)

space("Work", [dev, crit])
space("Friends", [direct])
EOF
}

# What bob does in murmure-dev while the app is open as alice.
bob() {
  URL="$URL" PASSWORD="$PASSWORD" python3 - "$1" <<'EOF'
import json, os, sys, urllib.error, urllib.parse, urllib.request, uuid

URL, PASSWORD = os.environ["URL"], os.environ["PASSWORD"]

def call(method, path, body=None, token=None):
    request = urllib.request.Request(URL + path, method=method,
        data=json.dumps(body).encode() if body is not None else None)
    request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(request) as response:
        return json.load(response)

def named(room):
    try:
        return call("GET", f"/_matrix/client/v3/rooms/{room}/state/m.room.name", token=bob)["name"]
    except urllib.error.HTTPError:
        return None

def send(text, **extra):
    call("PUT", f"/_matrix/client/v3/rooms/{room}/send/m.room.message/{uuid.uuid4()}",
         {"msgtype": "m.text", "body": text, **extra}, bob)

bob = call("POST", "/_matrix/client/v3/login", {
    "type": "m.login.password",
    "identifier": {"type": "m.id.user", "user": "bob"},
    "password": PASSWORD,
    "initial_device_display_name": "seed",
})["access_token"]
rooms = call("GET", "/_matrix/client/v3/joined_rooms", token=bob)["joined_rooms"]
room = next(room for room in rooms if named(room) == "murmure-dev")

match sys.argv[1]:
    case "typing":
        call("PUT", f"/_matrix/client/v3/rooms/{room}/typing/@bob:localhost",
             {"typing": True, "timeout": 15000}, bob)
    case "read":
        latest = call("GET", f"/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=1",
                      token=bob)["chunk"][0]["event_id"]
        call("POST", f"/_matrix/client/v3/rooms/{room}/receipt/m.read/{urllib.parse.quote(latest)}",
             {}, bob)
    case "mention":
        send("alice: one more thing, the divider looks right to me.",
             **{"m.mentions": {"user_ids": ["@alice:localhost"]}})
    case "burst":
        for line in range(1, 31):
            send(f"Unread line {line} of 30.")
call("POST", "/_matrix/client/v3/logout", {}, bob)
EOF
}

case "${1:-up}" in
  up) up ;;
  down) docker rm -f "$NAME" >/dev/null 2>&1 || true ;;
  reset) docker rm -f "$NAME" >/dev/null 2>&1 || true; rm -rf "$DATA" ;;
  bob)
    case "${2:-}" in
      typing|read|mention|burst) bob "$2" ;;
      *) echo "usage: $0 bob typing|read|mention|burst" >&2; exit 2 ;;
    esac ;;
  *) echo "usage: $0 [up|down|reset|bob typing|read|mention|burst]" >&2; exit 2 ;;
esac
