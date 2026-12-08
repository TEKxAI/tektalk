import Foundation
import Darwin

/// Optional runtime bridge; every Secret operation fails closed if Core is absent.
final class SecretDevice {
    private let library: UnsafeMutableRawPointer
    private var handle: UnsafeMutableRawPointer?
    private typealias Create = @convention(c) (UnsafePointer<CChar>, UnsafePointer<CChar>) -> UnsafeMutableRawPointer?
    private typealias Restore = @convention(c) (UnsafePointer<CChar>) -> UnsafeMutableRawPointer?
    private typealias Destroy = @convention(c) (UnsafeMutableRawPointer?) -> Void
    private typealias Read = @convention(c) (UnsafeMutableRawPointer?) -> UnsafeMutablePointer<CChar>?
    private typealias Free = @convention(c) (UnsafeMutablePointer<CChar>?) -> Void
    private typealias Begin = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>, UnsafePointer<CChar>, UInt64, UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
    private typealias Accept = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>, UnsafePointer<CChar>, UnsafePointer<CChar>, UInt64, UnsafePointer<CChar>) -> Int32
    private typealias Encrypt = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>, UInt64, UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
    private typealias Decrypt = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
    private func symbol<T>(_ name: String, _ type: T.Type) -> T? { dlsym(library, name).map { unsafeBitCast($0, to: type) } }
    private init?(user: UUID?, device: UUID?, snapshot: String?) {
        let path = Bundle.main.privateFrameworksPath.map { $0 + "/libtektalk_client_core.dylib" } ?? "libtektalk_client_core.dylib"
        guard let module = dlopen(path, RTLD_NOW | RTLD_LOCAL) else { return nil }
        library = module; handle = nil
        if let snapshot, let restore = symbol("tektalk_secret_restore_json", Restore.self) { handle = snapshot.withCString { restore($0) } }
        else if let user, let device, let create = symbol("tektalk_secret_device_create", Create.self) {
            handle = user.uuidString.lowercased().withCString { u in device.uuidString.lowercased().withCString { create(u, $0) } }
        }
        if handle == nil { return nil }
    }
    convenience init?(userID: UUID, deviceID: UUID) { self.init(user: userID, device: deviceID, snapshot: nil) }
    convenience init?(snapshot: String) { self.init(user: nil, device: nil, snapshot: snapshot) }
    deinit { symbol("tektalk_secret_device_destroy", Destroy.self)?(handle); dlclose(library) }
    private func take(_ value: UnsafeMutablePointer<CChar>?) -> String? {
        guard let value, let free = symbol("tektalk_string_destroy", Free.self) else { return nil }
        defer { free(value) }; return String(cString: value)
    }
    var publicBundleJSON: String? { symbol("tektalk_secret_public_bundle_json", Read.self).flatMap { take($0(handle)) } }
    var snapshotJSON: String? { symbol("tektalk_secret_snapshot_json", Read.self).flatMap { take($0(handle)) } }
    func begin(conversation: String, kind: String, epoch: UInt64, bundles: String) -> String? {
        guard let begin = symbol("tektalk_secret_begin_epoch_json", Begin.self) else { return nil }
        return conversation.withCString { c in kind.withCString { k in bundles.withCString { take(begin(handle, c, k, epoch, $0)) } } }
    }
    func accept(conversation: String, sender: String, kind: String, epoch: UInt64, wrapped: String) -> Bool {
        guard let accept = symbol("tektalk_secret_accept_key_json", Accept.self) else { return false }
        return conversation.withCString { c in sender.withCString { s in kind.withCString { k in wrapped.withCString { accept(handle, c, s, k, epoch, $0) == 1 } } } }
    }
    func encrypt(conversation: String, epoch: UInt64, plaintext: String) -> String? {
        guard let encrypt = symbol("tektalk_secret_encrypt_json", Encrypt.self) else { return nil }
        return conversation.withCString { c in plaintext.withCString { take(encrypt(handle, c, epoch, $0)) } }
    }
    func decrypt(message: String) -> String? {
        guard let decrypt = symbol("tektalk_secret_decrypt_json", Decrypt.self) else { return nil }
        return message.withCString { take(decrypt(handle, $0)) }
    }
}
