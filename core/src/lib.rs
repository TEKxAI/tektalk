//! Cross-platform deterministic state for the TEKtalk mobile clients.
//!
//! Swift and Kotlin/JNI consume the stable C ABI declared in
//! `include/tektalk/ffi.h`; Rust types and ownership stay inside this crate.

use std::{collections::HashMap, ffi::{CStr, CString}};

pub mod id;
pub mod adaptive_transport;
pub mod mtproto;
pub mod plugin;
pub mod secret_chat;
#[cfg(not(target_arch = "wasm32"))]
pub mod storage;
#[cfg(target_arch = "wasm32")]
mod browser;
pub mod transport;

#[cfg(target_os = "android")]
mod android_jni;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Direction {
    ClientToServer,
    ServerToClient,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TektalkAcceptResult {
    Accepted = 0,
    InvalidParity = 1,
    Replayed = 2,
}

#[derive(Debug)]
struct SessionState {
    _session_id: i64,
    content_sequence: i32,
    last_client_message_id: Option<i64>,
    last_server_message_id: Option<i64>,
}

impl SessionState {
    fn new(session_id: i64) -> Self {
        Self {
            _session_id: session_id,
            content_sequence: 0,
            last_client_message_id: None,
            last_server_message_id: None,
        }
    }

    fn next_content_sequence(&mut self) -> Option<i32> {
        let sequence = self.content_sequence.checked_mul(2)?.checked_add(1)?;
        self.content_sequence = self.content_sequence.checked_add(1)?;
        Some(sequence)
    }

    fn accept_message_id(
        &mut self,
        message_id: i64,
        direction: Direction,
    ) -> TektalkAcceptResult {
        let modulo = message_id.rem_euclid(4);
        let valid = match direction {
            Direction::ClientToServer => modulo == 0,
            Direction::ServerToClient => modulo == 1 || modulo == 3,
        };
        if !valid {
            return TektalkAcceptResult::InvalidParity;
        }

        let last = match direction {
            Direction::ClientToServer => &mut self.last_client_message_id,
            Direction::ServerToClient => &mut self.last_server_message_id,
        };
        if last.is_some_and(|previous| message_id <= previous) {
            return TektalkAcceptResult::Replayed;
        }
        *last = Some(message_id);
        TektalkAcceptResult::Accepted
    }
}

/// Opaque owner for a client session crossing the C ABI.
#[repr(C)]
pub struct TektalkSession {
    state: SessionState,
    client_message_ids: mtproto::MessageIdGenerator,
    server_message_ids: mtproto::MessageIdGenerator,
}

#[repr(C)]
pub struct TektalkSnowflake {
    generator: id::SnowflakeGenerator,
}

/// Opaque encrypted account database crossing native ABIs.
#[cfg(not(target_arch = "wasm32"))]
#[repr(C)]
pub struct TektalkAccountStore {
    store: storage::AccountStore,
}

/// Device-scoped Secret Chat state. Snapshots contain secrets and MUST be
/// encrypted/authenticated by the host platform before durable storage.
#[repr(C)]
pub struct TektalkSecretDevice {
    keys: secret_chat::DeviceKeyPair,
    senders: HashMap<(String, u64), secret_chat::SenderKey>,
    receivers: HashMap<(String, u64, u64, String), secret_chat::SenderKey>,
    replay: secret_chat::ReplayGuard,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SecretSnapshot {
    version: u32,
    bundle: secret_chat::DeviceBundle,
    x25519: [u8; 32],
    ml_kem_seed: Vec<u8>,
    senders: Vec<(String, u64, secret_chat::SenderKey)>,
    receivers: Vec<ReceiverSnapshot>,
    replay: Vec<ReplaySnapshot>,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum ReceiverSnapshot {
    V2((String, u64, u64, String, secret_chat::SenderKey)),
    V1((String, u64, String, secret_chat::SenderKey)),
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum ReplaySnapshot {
    V2((String, String, u64, u64, Vec<u64>)),
    V1((String, String, u64, Vec<u64>)),
}

/// Exports secret state for platform-protected storage, never for the server.
/// # Safety
/// The device must be live and serialized. Release the result with string_destroy.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_snapshot_json(device: *const TektalkSecretDevice) -> *mut std::ffi::c_char {
    let Some(device) = (unsafe { device.as_ref() }) else { return std::ptr::null_mut(); };
    let (bundle, x25519, ml_kem_seed) = device.keys.export_identity();
    let mut snapshot = SecretSnapshot {
        version: 1, bundle, x25519, ml_kem_seed,
        senders: device.senders.iter().map(|((c, e), k)| (c.clone(), *e, k.clone())).collect(),
        receivers: device.receivers.iter().map(|((c, e, g, s), k)| ReceiverSnapshot::V2((c.clone(), *e, *g, s.clone(), k.clone()))).collect(),
        replay: device.replay.export().into_iter().map(ReplaySnapshot::V2).collect(),
    };
    let json = serde_json::to_string(&snapshot);
    use zeroize::Zeroize;
    snapshot.x25519.zeroize(); snapshot.ml_kem_seed.zeroize();
    json.ok().map(c_string).unwrap_or(std::ptr::null_mut())
}

/// Restores a snapshot after the host authenticates/decrypts its local storage.
/// # Safety
/// The argument must be live, NUL-terminated UTF-8. The returned handle is owned.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_restore_json(snapshot_json: *const std::ffi::c_char) -> *mut TektalkSecretDevice {
    let Some(json) = (unsafe { utf8(snapshot_json) }) else { return std::ptr::null_mut(); };
    let Ok(mut snapshot) = serde_json::from_str::<SecretSnapshot>(json) else { return std::ptr::null_mut(); };
    if snapshot.version != 1 { return std::ptr::null_mut(); }
    let restored = secret_chat::DeviceKeyPair::restore_identity(snapshot.bundle, snapshot.x25519, &snapshot.ml_kem_seed);
    use zeroize::Zeroize;
    snapshot.x25519.zeroize(); snapshot.ml_kem_seed.zeroize();
    let Ok(keys) = restored else { return std::ptr::null_mut(); };
    Box::into_raw(Box::new(TektalkSecretDevice {
        keys,
        senders: snapshot.senders.into_iter().map(|(c,e,k)| ((c,e),k)).collect(),
        receivers: snapshot.receivers.into_iter().map(|row| match row {
            ReceiverSnapshot::V2((c,e,g,s,k)) => ((c,e,g,s),k),
            ReceiverSnapshot::V1((c,e,s,k)) => ((c,e,1,s),k),
        }).collect(),
        replay: secret_chat::ReplayGuard::restore(snapshot.replay.into_iter().map(|row| match row {
            ReplaySnapshot::V2(value) => value,
            ReplaySnapshot::V1((c,s,e,counters)) => (c,s,e,1,counters),
        }).collect()),
    }))
}

fn c_string(value: String) -> *mut std::ffi::c_char {
    CString::new(value).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

unsafe fn utf8<'a>(value: *const std::ffi::c_char) -> Option<&'a str> {
    if value.is_null() { return None; }
    // SAFETY: The caller guarantees a live, NUL-terminated string.
    unsafe { CStr::from_ptr(value) }.to_str().ok()
}

fn secret_policy(kind: &str, epoch: u64) -> Option<secret_chat::SecretChatPolicy> {
    let kind = match kind {
        "one_to_one" => secret_chat::ConversationKind::OneToOne,
        "group" => secret_chat::ConversationKind::Group,
        _ => return None,
    };
    Some(secret_chat::SecretChatPolicy { enabled: true, kind, required_suite: secret_chat::SUITE.into(), epoch })
}

/// Creates the device identity used by all opt-in Secret Chats on this device.
///
/// # Safety
/// Both arguments must be live, NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_device_create(user_id: *const std::ffi::c_char, device_id: *const std::ffi::c_char) -> *mut TektalkSecretDevice {
    let (Some(user_id), Some(device_id)) = (unsafe { utf8(user_id) }, unsafe { utf8(device_id) }) else { return std::ptr::null_mut(); };
    Box::into_raw(Box::new(TektalkSecretDevice {
        keys: secret_chat::DeviceKeyPair::generate(user_id, device_id),
        senders: HashMap::new(), receivers: HashMap::new(), replay: secret_chat::ReplayGuard::default(),
    }))
}

/// # Safety
/// The pointer must be uniquely owned and returned by `tektalk_secret_device_create`.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_device_destroy(device: *mut TektalkSecretDevice) {
    if !device.is_null() { drop(unsafe { Box::from_raw(device) }); }
}

/// Returns a JSON public bundle. Release it with `tektalk_string_destroy`.
///
/// # Safety
/// `device` must be a live Secret Chat handle and access must be serialized.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_public_bundle_json(device: *const TektalkSecretDevice) -> *mut std::ffi::c_char {
    let Some(device) = (unsafe { device.as_ref() }) else { return std::ptr::null_mut(); };
    c_string(serde_json::to_string(&device.keys.bundle).unwrap_or_default())
}

/// Creates a fresh sender key for the epoch and returns wrapped-key packets as
/// JSON. The JSON input is an array of public `DeviceBundle` values.
///
/// # Safety
/// Pointers must be live and access to `device` must be serialized.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_begin_epoch_json(
    device: *mut TektalkSecretDevice,
    conversation_id: *const std::ffi::c_char,
    kind: *const std::ffi::c_char,
    epoch: u64,
    bundles_json: *const std::ffi::c_char,
) -> *mut std::ffi::c_char {
    let (Some(device), Some(conversation_id), Some(kind), Some(bundles_json)) = (
        unsafe { device.as_mut() }, unsafe { utf8(conversation_id) }, unsafe { utf8(kind) }, unsafe { utf8(bundles_json) }
    ) else { return std::ptr::null_mut(); };
    let (Some(policy), Ok(bundles)) = (secret_policy(kind, epoch), serde_json::from_str::<Vec<secret_chat::DeviceBundle>>(bundles_json)) else { return std::ptr::null_mut(); };
    // Repeated opt-in or device discovery must not replace a live epoch key or
    // reset its counter: old messages must remain decryptable.
    let sender = device.senders.entry((conversation_id.into(), epoch))
        .or_insert_with(|| secret_chat::SenderKey::generate(epoch));
    if sender.pq_rekey_due() { sender.pq_rekey(); }
    let Ok(packets) = secret_chat::distribute_sender_key(conversation_id, sender, &bundles, &policy) else { return std::ptr::null_mut(); };
    c_string(serde_json::to_string(&packets).unwrap_or_default())
}

/// Imports one wrapped sender key received from another member device.
///
/// # Safety
/// Pointers must be live and access to `device` must be serialized.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_accept_key_json(
    device: *mut TektalkSecretDevice,
    conversation_id: *const std::ffi::c_char,
    sender_device_id: *const std::ffi::c_char,
    kind: *const std::ffi::c_char,
    epoch: u64,
    wrapped_json: *const std::ffi::c_char,
) -> i32 {
    let (Some(device), Some(conversation_id), Some(sender_device_id), Some(kind), Some(wrapped_json)) = (
        unsafe { device.as_mut() }, unsafe { utf8(conversation_id) }, unsafe { utf8(sender_device_id) }, unsafe { utf8(kind) }, unsafe { utf8(wrapped_json) }
    ) else { return 0; };
    let (Some(policy), Ok(wrapped)) = (secret_policy(kind, epoch), serde_json::from_str::<secret_chat::WrappedSenderKey>(wrapped_json)) else { return 0; };
    let Ok(sender) = secret_chat::unwrap_sender_key(conversation_id, &device.keys, &wrapped, &policy) else { return 0; };
    let generation=wrapped.generation;
    device.receivers.entry((conversation_id.into(), epoch, generation, sender_device_id.into())).or_insert(sender);
    1
}

/// Encrypts UTF-8 plaintext and returns an `EncryptedMessage` JSON value.
///
/// # Safety
/// Pointers must be live and access to `device` must be serialized.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_encrypt_json(
    device: *mut TektalkSecretDevice,
    conversation_id: *const std::ffi::c_char,
    epoch: u64,
    plaintext: *const std::ffi::c_char,
) -> *mut std::ffi::c_char {
    let (Some(device), Some(conversation_id), Some(plaintext)) = (unsafe { device.as_mut() }, unsafe { utf8(conversation_id) }, unsafe { utf8(plaintext) }) else { return std::ptr::null_mut(); };
    let Some(sender) = device.senders.get_mut(&(conversation_id.into(), epoch)) else { return std::ptr::null_mut(); };
    let Ok(message) = sender.encrypt(conversation_id, &device.keys.bundle.device_id, plaintext.as_bytes()) else { return std::ptr::null_mut(); };
    c_string(serde_json::to_string(&message).unwrap_or_default())
}

/// Decrypts an `EncryptedMessage` JSON value and returns UTF-8 plaintext.
/// Replays and authentication failures return NULL.
///
/// # Safety
/// Pointers must be live and access to `device` must be serialized.
#[no_mangle]
pub unsafe extern "C" fn tektalk_secret_decrypt_json(device: *mut TektalkSecretDevice, message_json: *const std::ffi::c_char) -> *mut std::ffi::c_char {
    let (Some(device), Some(message_json)) = (unsafe { device.as_mut() }, unsafe { utf8(message_json) }) else { return std::ptr::null_mut(); };
    let Ok(message) = serde_json::from_str::<secret_chat::EncryptedMessage>(message_json) else { return std::ptr::null_mut(); };
    let plaintext = if message.sender_device_id == device.keys.bundle.device_id {
        let Some(sender) = device.senders.get_mut(&(message.conversation_id.clone(), message.epoch)) else { return std::ptr::null_mut(); };
        sender.decrypt(&message, &mut device.replay)
    } else {
        let Some(sender) = device.receivers.get_mut(&(message.conversation_id.clone(), message.epoch, message.generation, message.sender_device_id.clone())) else { return std::ptr::null_mut(); };
        sender.decrypt(&message, &mut device.replay)
    };
    let Ok(plaintext) = plaintext else { return std::ptr::null_mut(); };
    String::from_utf8(plaintext).ok().map(c_string).unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// A non-null pointer must have been returned by a TEKtalk JSON/string API.
#[no_mangle]
pub unsafe extern "C" fn tektalk_string_destroy(value: *mut std::ffi::c_char) {
    if !value.is_null() {
        use zeroize::Zeroize;
        let mut bytes = unsafe { CString::from_raw(value) }.into_bytes_with_nul();
        bytes.zeroize();
    }
}

/// Opens an account-scoped SQLCipher store. Failure is closed: a null handle
/// is returned if SQLCipher is unavailable or the file cannot be decrypted.
///
/// # Safety
/// `root_utf8` must be a null-terminated UTF-8 string and `key` must point to
/// exactly 32 readable bytes.
#[cfg(not(target_arch = "wasm32"))]
#[no_mangle]
pub unsafe extern "C" fn tektalk_database_open(
    root_utf8: *const std::ffi::c_char,
    key: *const u8,
    key_length: usize,
    max_open_conversations: u32,
) -> *mut TektalkAccountStore {
    if root_utf8.is_null() || key.is_null() || key_length != 32 {
        return std::ptr::null_mut();
    }
    // SAFETY: Required by the public function contract.
    let Ok(root) = unsafe { CStr::from_ptr(root_utf8) }.to_str() else {
        return std::ptr::null_mut();
    };
    // SAFETY: Length and readability are required by the public contract.
    let key = unsafe { std::slice::from_raw_parts(key, key_length) };
    storage::AccountStore::open(root, key, max_open_conversations as usize)
        .map(|store| Box::into_raw(Box::new(TektalkAccountStore { store })))
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// A non-null pointer must be a uniquely owned handle returned by
/// [`tektalk_database_open`].
#[cfg(not(target_arch = "wasm32"))]
#[no_mangle]
pub unsafe extern "C" fn tektalk_database_close(database: *mut TektalkAccountStore) {
    if !database.is_null() {
        // SAFETY: Required by the public function contract.
        drop(unsafe { Box::from_raw(database) });
    }
}

/// Lazily creates/opens one encrypted conversation database.
///
/// # Safety
/// `database` must be a live handle returned by [`tektalk_database_open`].
#[cfg(not(target_arch = "wasm32"))]
#[no_mangle]
pub unsafe extern "C" fn tektalk_database_open_conversation(
    database: *mut TektalkAccountStore,
    conversation_id: i64,
) -> i32 {
    // SAFETY: Required by the public function contract. Null is handled.
    unsafe { database.as_ref() }
        .and_then(|database| database.store.conversation(conversation_id).ok())
        .map(|_| 1)
        .unwrap_or(0)
}

/// Returns the number of cached conversation handles, or -1 on error.
///
/// # Safety
/// `database` must be a live handle returned by [`tektalk_database_open`].
#[cfg(not(target_arch = "wasm32"))]
#[no_mangle]
pub unsafe extern "C" fn tektalk_database_open_handle_count(
    database: *const TektalkAccountStore,
) -> i32 {
    // SAFETY: Required by the public function contract. Null is handled.
    unsafe { database.as_ref() }
        .and_then(|database| database.store.open_handle_count().ok())
        .and_then(|count| i32::try_from(count).ok())
        .unwrap_or(-1)
}

#[no_mangle]
pub extern "C" fn tektalk_session_create(session_id: i64) -> *mut TektalkSession {
    Box::into_raw(Box::new(TektalkSession {
        state: SessionState::new(session_id),
        client_message_ids: mtproto::MessageIdGenerator::new(mtproto::Direction::ClientToServer),
        server_message_ids: mtproto::MessageIdGenerator::new(mtproto::Direction::ServerToClient),
    }))
}

#[no_mangle]
pub extern "C" fn tektalk_snowflake_create(node_id: u16) -> *mut TektalkSnowflake {
    let Ok(generator) = id::SnowflakeGenerator::new(node_id) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(TektalkSnowflake { generator }))
}

/// # Safety
///
/// A non-null pointer must be a uniquely owned live handle returned by
/// [`tektalk_snowflake_create`].
#[no_mangle]
pub unsafe extern "C" fn tektalk_snowflake_destroy(generator: *mut TektalkSnowflake) {
    if !generator.is_null() {
        // SAFETY: Required by the public function contract.
        drop(unsafe { Box::from_raw(generator) });
    }
}

/// # Safety
///
/// A non-null pointer must be a live handle returned by
/// [`tektalk_snowflake_create`]. Access must be serialized by the caller.
#[no_mangle]
pub unsafe extern "C" fn tektalk_snowflake_next(generator: *mut TektalkSnowflake) -> i64 {
    // SAFETY: Required by the public function contract. Null is handled.
    unsafe { generator.as_ref() }
        .and_then(|generator| generator.generator.next_id().ok())
        .unwrap_or(-1)
}

/// Releases a session allocated by [`tektalk_session_create`].
///
/// A null pointer is accepted. Any non-null pointer must have been returned by
/// `tektalk_session_create` and must not be released more than once.
///
/// # Safety
///
/// A non-null `session` must be a live handle returned by
/// [`tektalk_session_create`] and uniquely owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn tektalk_session_destroy(session: *mut TektalkSession) {
    if !session.is_null() {
        // SAFETY: The caller contract requires unique ownership of a pointer
        // created by Box::into_raw in tektalk_session_create.
        drop(unsafe { Box::from_raw(session) });
    }
}

/// Returns the next odd content-related sequence number, or `-1` for a null or
/// exhausted session.
///
/// # Safety
///
/// A non-null `session` must be a live handle returned by
/// [`tektalk_session_create`]. Access to a handle must be serialized.
#[no_mangle]
pub unsafe extern "C" fn tektalk_session_next_content_sequence(
    session: *mut TektalkSession,
) -> i32 {
    // SAFETY: as_mut only creates a reference for a non-null pointer. The C ABI
    // requires the caller to serialize access to each opaque session handle.
    unsafe { session.as_mut() }
        .and_then(|session| session.state.next_content_sequence())
        .unwrap_or(-1)
}

/// Validates message-ID direction parity and monotonically increasing order.
///
/// # Safety
///
/// A non-null `session` must be a live handle returned by
/// [`tektalk_session_create`]. Access to a handle must be serialized.
#[no_mangle]
pub unsafe extern "C" fn tektalk_session_accept_message_id(
    session: *mut TektalkSession,
    message_id: i64,
    client_to_server: i32,
) -> TektalkAcceptResult {
    // SAFETY: See tektalk_session_next_content_sequence. A null handle maps to
    // the legacy conservative result and is never dereferenced.
    let Some(session) = (unsafe { session.as_mut() }) else {
        return TektalkAcceptResult::Replayed;
    };
    let direction = if client_to_server != 0 {
        Direction::ClientToServer
    } else {
        Direction::ServerToClient
    };
    session.state.accept_message_id(message_id, direction)
}

/// Generates an MTProto 2.0-compliant wire message ID.
///
/// # Safety
///
/// A non-null `session` must be a live handle returned by
/// [`tektalk_session_create`]. Access to a handle must be serialized.
#[no_mangle]
pub unsafe extern "C" fn tektalk_session_next_mtproto_message_id(
    session: *mut TektalkSession,
    client_to_server: i32,
) -> i64 {
    // SAFETY: Required by the public function contract. Null is handled.
    let Some(session) = (unsafe { session.as_ref() }) else { return -1; };
    let generator = if client_to_server != 0 {
        &session.client_message_ids
    } else {
        &session.server_message_ids
    };
    generator.next_id().unwrap_or(-1)
}

/// Verifies SHA-256 and Ed25519 before a downloaded plugin may be loaded.
///
/// # Safety
/// `bytes` must reference `length` readable bytes. The remaining pointers must
/// reference 32, 64 and 32 readable bytes respectively.
#[no_mangle]
pub unsafe extern "C" fn tektalk_plugin_verify_artifact(
    bytes: *const u8,
    length: usize,
    expected_sha256: *const u8,
    signature: *const u8,
    public_key: *const u8,
) -> i32 {
    if bytes.is_null() || expected_sha256.is_null() || signature.is_null() || public_key.is_null() {
        return 0;
    }
    // SAFETY: buffer sizes are required by the public C ABI contract.
    let artifact = unsafe { std::slice::from_raw_parts(bytes, length) };
    let digest: &[u8; 32] = unsafe { std::slice::from_raw_parts(expected_sha256, 32) }.try_into().expect("fixed length");
    let signature: &[u8; 64] = unsafe { std::slice::from_raw_parts(signature, 64) }.try_into().expect("fixed length");
    let public_key: &[u8; 32] = unsafe { std::slice::from_raw_parts(public_key, 32) }.try_into().expect("fixed length");
    if plugin::verify_artifact(artifact, digest, signature, public_key) { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    #[test]
    fn preserves_session_id_and_generates_odd_content_sequences() {
        let mut session = SessionState::new(42);
        assert_eq!(session._session_id, 42);
        assert_eq!(session.next_content_sequence(), Some(1));
        assert_eq!(session.next_content_sequence(), Some(3));
        assert_eq!(session.next_content_sequence(), Some(5));
    }

    #[test]
    fn rejects_sequence_overflow_without_panicking() {
        let mut session = SessionState::new(1);
        session.content_sequence = i32::MAX / 2 + 1;
        assert_eq!(session.next_content_sequence(), None);
    }

    #[test]
    fn enforces_direction_parity_and_replay_order() {
        let mut session = SessionState::new(42);
        assert_eq!(
            session.accept_message_id(0x1_0000_0000, Direction::ClientToServer),
            TektalkAcceptResult::Accepted
        );
        assert_eq!(
            session.accept_message_id(0x1_0000_0000, Direction::ClientToServer),
            TektalkAcceptResult::Replayed
        );
        assert_eq!(
            session.accept_message_id(0x1_0000_0002, Direction::ClientToServer),
            TektalkAcceptResult::InvalidParity
        );
        assert_eq!(
            session.accept_message_id(0x1_0000_0001, Direction::ServerToClient),
            TektalkAcceptResult::Accepted
        );
        assert_eq!(
            session.accept_message_id(0x1_0000_0005, Direction::ServerToClient),
            TektalkAcceptResult::Accepted
        );
        assert_eq!(
            session.accept_message_id(0x1_0000_0003, Direction::ServerToClient),
            TektalkAcceptResult::Replayed
        );
    }

    #[test]
    fn tracks_directions_independently_and_normalizes_negative_modulo() {
        let mut session = SessionState::new(7);
        assert_eq!(
            session.accept_message_id(4, Direction::ClientToServer),
            TektalkAcceptResult::Accepted
        );
        assert_eq!(
            session.accept_message_id(1, Direction::ServerToClient),
            TektalkAcceptResult::Accepted
        );
        assert_eq!(
            session.accept_message_id(-4, Direction::ClientToServer),
            TektalkAcceptResult::Replayed
        );

        let mut negative = SessionState::new(8);
        assert_eq!(
            negative.accept_message_id(-4, Direction::ClientToServer),
            TektalkAcceptResult::Accepted
        );
        assert_eq!(
            negative.accept_message_id(-3, Direction::ServerToClient),
            TektalkAcceptResult::Accepted
        );
    }

    #[test]
    fn ffi_round_trip_preserves_legacy_contract() {
        let session = tektalk_session_create(99);
        assert!(!session.is_null());
        // SAFETY: session is live and access is serialized in this test.
        unsafe {
            assert_eq!(tektalk_session_next_content_sequence(session), 1);
            assert_eq!(
                tektalk_session_accept_message_id(session, 4, 1),
                TektalkAcceptResult::Accepted
            );
            assert_eq!(
                tektalk_session_accept_message_id(session, 4, 1),
                TektalkAcceptResult::Replayed
            );
        }
        // SAFETY: session was created above and is released exactly once.
        unsafe { tektalk_session_destroy(session) };
    }

    #[test]
    fn ffi_null_handle_is_conservative() {
        // SAFETY: Null is explicitly accepted by the ABI.
        unsafe {
            assert_eq!(tektalk_session_next_content_sequence(ptr::null_mut()), -1);
            assert_eq!(
                tektalk_session_accept_message_id(ptr::null_mut(), 4, 1),
                TektalkAcceptResult::Replayed
            );
            tektalk_session_destroy(ptr::null_mut());
        }
    }

    #[test]
    fn ffi_discriminants_match_c_header() {
        assert_eq!(TektalkAcceptResult::Accepted as i32, 0);
        assert_eq!(TektalkAcceptResult::InvalidParity as i32, 1);
        assert_eq!(TektalkAcceptResult::Replayed as i32, 2);
    }

    #[test]
    fn ffi_rejects_null_plugin_artifact() {
        assert_eq!(unsafe { tektalk_plugin_verify_artifact(ptr::null(), 0, ptr::null(), ptr::null(), ptr::null()) }, 0);
    }

    #[test]
    fn ffi_generators_enforce_their_distinct_layouts() {
        let snowflake = tektalk_snowflake_create(17);
        let session = tektalk_session_create(1);
        unsafe {
            let persisted = tektalk_snowflake_next(snowflake);
            assert_eq!(id::SnowflakeGenerator::decode(persisted).node_id, 17);
            let client_wire = tektalk_session_next_mtproto_message_id(session, 1);
            let server_wire = tektalk_session_next_mtproto_message_id(session, 0);
            assert_eq!(client_wire.rem_euclid(4), 0);
            assert_eq!(server_wire.rem_euclid(4), 1);
            tektalk_snowflake_destroy(snowflake);
            tektalk_session_destroy(session);
        }
    }
}
