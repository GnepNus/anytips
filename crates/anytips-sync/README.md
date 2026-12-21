# anytips-sync

`anytips-sync` contains the LAN transport layer used by AnyTips. It is
independent from vault storage and CRDT logic.

## Security properties

- Device identities hold a 32-byte X25519 static private key. On Windows the
  private key file is protected with user-scoped DPAPI (`CryptProtectData`) and
  never leaves the device.
- First-time pairing uses `Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s`. The PSK is
  derived from a random eight-character, one-time code with a five-minute
  lifetime. The code alphabet omits ambiguous characters.
- Trusted reconnects use `Noise_XX_25519_ChaChaPoly_BLAKE2s`, authenticate both
  device keys, then require an exact constant-time match against the pinned
  public key stored in `PeerRegistry`.
- A post-handshake confirmation frame prevents a Noise initiator from
  considering a mismatched PSK successful before the responder validates its
  final handshake message.
- Logical frames are capped at 16 MiB by default and split into at most 60 KB
  Noise transport messages. Frame lengths are checked before allocation.
- `PeerRegistry` writes `peers.json` via temp-file, `sync_all`, and rename. It
  stores public keys and sync metadata only. Revoked entries cannot be silently
  restored; callers must explicitly remove them before pairing again.
- mDNS advertises `_anytips._tcp.local.` with protocol version, stable device id,
  and display name only. Vault metadata and record content are never advertised.

## Primary API

```rust
use anytips_sync::{
    DeviceIdentity, MdnsBrowser, MdnsPublisher, PairingCode, SecureChannel,
};

let identity = DeviceIdentity::load_or_create(root, "Workstation")?;
let code = PairingCode::generate(anytips_sync::DEFAULT_PAIRING_TTL);
let mut channel = SecureChannel::connect_pairing(stream, &identity, &code)?;
channel.send_frame(b"encrypted application frame")?;
let reply = channel.recv_frame()?;
```

The application layer is responsible for session request/response records,
vault-key delivery, Automerge sync messages, platform clipboard handling, and
policy decisions such as epoch rotation.

## Testing

Unit tests cover pairing-code normalization and expiry, DPAPI identity reload,
loopback Noise handshakes, wrong-code rejection, pinned-key rejection, tampered
transport data, empty/oversized frames, multi-chunk frames, and registry
persistence/revocation. mDNS startup and shutdown should also be smoke-tested on
two physical Windows machines on a private network because multicast behavior
depends on firewall and adapter configuration.
