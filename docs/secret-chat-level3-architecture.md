# TEKtalk Secret Level 3 architecture

Status: implemented baseline for opt-in 1:1 and group conversations. The normal MTProto 2.0 transport remains available; Secret mode changes content protection and device trust, not the outer transport.

## Security target

Level 3 means every enabled device participates independently, messages use a one-time symmetric message key, and fresh hybrid post-quantum material periodically heals a compromised sender chain. The server stores device public bundles, per-device wrapped sender keys, and ciphertext. It never receives plaintext sender keys.

The mandatory suite is `TEKTALK_LEVEL3_X25519_MLKEM768_AES256GCMSIV_SHA256`. A client rejects missing or weaker suites instead of silently falling back.

| Property | Mechanism |
|---|---|
| Multi-device trust | A mobile session explicitly approves a short-lived QR link for each Web, macOS, or Windows device |
| Per-device secrecy | A sender key is wrapped separately to every recipient device with a fresh X25519 + ML-KEM-768 hybrid exchange |
| Per-message secrecy | HKDF advances the sender chain and derives a new AES-256-GCM-SIV key for each counter |
| Out-of-order delivery | Receivers retain at most 2,000 skipped message keys and reject replayed counters |
| Post-compromise recovery | A new hybrid generation is distributed every 50 sent messages and whenever membership changes |
| Group changes | Epoch increments invalidate old membership; removed devices receive no keys for the new epoch |
| Local protection | Core snapshots contain secrets and must be stored using Keychain/Keystore/DPAPI-backed encrypted storage |

## Message and key flow

```mermaid
sequenceDiagram
    participant S as Sender device
    participant API as TEKtalk server
    participant R as Recipient device
    S->>API: Fetch active device bundles
    S->>S: Create sender chain generation
    loop Each recipient device
        S->>S: X25519 + ML-KEM-768 wrap
        S->>API: Upload wrapped generation key
    end
    R->>API: Fetch its wrapped key
    R->>R: Hybrid decapsulation
    S->>S: HKDF next message key
    S->>API: Upload authenticated ciphertext
    R->>API: Fetch ciphertext
    R->>R: HKDF and authenticated decrypt
```

Associated data binds the conversation, epoch, generation, sender device, counter, and suite. A changed field causes authenticated decryption to fail. Each generation has its own counter space and database uniqueness constraint.

## Desktop QR login

Web, macOS, and Windows request a random 256-bit link secret. The server stores only an HMAC digest and returns a QR URI valid for three minutes. Android or iOS opens the URI under an already authenticated session and approves it. The desktop must prove possession of the secret while polling; the result can be claimed once. Access and refresh tokens are minted only at claim time and are never stored in the QR challenge row.

```mermaid
sequenceDiagram
    participant PC as Desktop/Web
    participant API as Auth API
    participant M as Trusted mobile
    PC->>API: Start link
    API-->>PC: QR(link id, secret, expiry)
    M->>API: Approve link with mobile access token
    API->>API: Create trusted desktop device
    PC->>API: Poll with link id + secret
    API-->>PC: One-time device tokens
```

QR approval establishes account-device authorization. Secret Chat then generates a device crypto identity and publishes its bundle. Users must be able to revoke the desktop device; a revocation forces a new group epoch.

## Trust boundary and remaining hardening

This release implements the Level 3 ratchet and pairwise per-device distribution. It does not claim protection from a fully malicious TEKtalk directory server substituting an entirely new device bundle. Closing that gap requires an account identity signature, auditable key transparency proofs, safety-number UI, and cross-signing new device keys during QR approval. Those are the next protocol version and must not be represented in the UI as already delivered.

Operational requirements are: TLS for every API, rate limits on link creation/polling, deletion of expired challenges, encrypted client snapshots, device-revocation notifications, and independent cryptographic review before production rollout.

## Compatibility

Messages and wrapped packets now include `generation` (default `1` for migration). Receiver snapshots accept the prior tuple format and restore it as generation 1. Database migration `004_device_link.sql` adds generation-aware primary/unique keys and the one-time device-link table.

## Dependency security baseline (December 2026)

The workspace commits `Cargo.lock`; CI and container builds consume that same resolution. Security audit verifies the committed lockfile rather than regenerating it on each scan. Dependency updates must refresh the lockfile, pass workspace tests and all platform builds, and rerun the real Secret Chat visual scenarios.

The current baseline uses `curve25519-dalek` 5.1.0 through `ed25519-dalek` 3 and `x25519-dalek` 3, addressing RUSTSEC-2026-0620. X25519 key generation uses the crate's OS-backed `getrandom` API. The wire key sizes and Secret Chat suite remain unchanged.

Client storage uses `rusqlite` 0.43 / `libsqlite3-sys` 0.40 with bundled SQLCipher 4.20.0 based on SQLite 3.54.1, addressing RUSTSEC-2026-0459 while preserving encrypted storage. SQLx moves to 0.9 to resolve the shared SQLite native-link dependency; PostgreSQL remains the server database. Existing tests must continue to reject a wrong SQLCipher key, tampered ciphertext and replayed messages.

Server JWT validation uses `jsonwebtoken` 10.3 with the AWS-LC provider to address CVE-2026-25537. Numeric expiration claims remain mandatory; a signed token with a string expiration is rejected. The dependency graph no longer includes the RSA crate, so the previous RUSTSEC-2023-0071 audit exception is removed.

## Desktop Secret Chat UI and automation

Web, macOS and Windows provide explicit Secret Chat opt-in for 1-1 and group conversations. Their send/history paths call the shared Rust Core; there is no server-side plaintext proxy or cryptographic JavaScript replacement. Incoming history passes authenticated Core decrypt and uses a ciphertext-bound local cache so a repeated history fetch does not bypass replay checking. Secret-mode failures never retry the plaintext send endpoint.

The browser compiles Core to WebAssembly with `scripts/build-core-web.sh`. Browser WebCrypto supplies OS-backed randomness and an unextractable AES-GCM snapshot-storage key. IndexedDB stores encrypted Core snapshots and cached plaintext; Web Locks serialize device-state access across tabs and restore the latest snapshot before each operation. macOS stores the same Core snapshot in Keychain. Windows uses user-bound DPAPI and flushes an atomic snapshot replacement before sending ciphertext.

The visual workflow must prove opt-in, encrypted outgoing delivery to an independent native Rust peer, encrypted reply, and repeated history loading for both 1-1 and group on every platform. Web additionally reloads the page to restore its encrypted snapshot. The combined video is packaged only when all five platform jobs succeed. These functional tests do not replace the independent protocol review described above.
