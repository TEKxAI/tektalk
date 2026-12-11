import Foundation

struct RegisterRequest: Codable { let phone, display_name, password, security_question, security_answer, device_name: String }
struct LoginRequest: Codable { let phone, password: String; let device_id: UUID?; let device_name: String }
struct VerifyDeviceRequest: Codable { let challenge_id: UUID; let answer: String }
struct Tokens: Codable { let access_token, refresh_token: String; let user_id: String; let device_id: UUID }
struct LoginResponse: Codable { let status: String; let tokens: Tokens?; let challenge_id: UUID?; let question: String? }
struct DeviceLinkStart: Codable { let device_name, platform: String }
struct DeviceLinkProof: Codable { let link_id: UUID; let secret: String }
struct DeviceLinkStarted: Codable { let link_id: UUID; let secret, qr_payload, qr_svg, expires_at: String }
struct DeviceLinkPoll: Codable { let status: String; let tokens: Tokens? }
struct HistoryRequest: Codable { let conversation_id: String; let before_message_id: Int64?; let limit: Int }
struct SendMessageRequest: Codable { let conversation_id, recipient_id: String; let client_message_id: UUID; let text: String }
struct ChatMessage: Codable, Identifiable, Equatable { let id: Int64; let conversation_id, sender_id, recipient_id: String; let client_message_id: UUID; let body, created_at: String }
struct SendMessageResponse: Codable { let message: ChatMessage; let deduplicated: Bool }

enum AuthMode { case login, register, verify }

enum Validation {
    static func auth(mode: AuthMode, phone: String, password: String, name: String, question: String, answer: String) -> String? {
        if mode == .verify { return answer.trimmingCharacters(in: .whitespacesAndNewlines).count < 2 ? "Vui lòng nhập câu trả lời bảo mật" : nil }
        guard phone.range(of: #"^\+[1-9][0-9]{7,14}$"#, options: .regularExpression) != nil else { return "Số điện thoại phải theo chuẩn E.164" }
        guard password.count >= 10, password.contains(where: { $0.isUppercase }), password.contains(where: { $0.isNumber }) else { return "Mật khẩu cần ít nhất 10 ký tự, một chữ hoa và một chữ số" }
        if mode == .register {
            guard name.trimmingCharacters(in: .whitespaces).count >= 2 else { return "Tên hiển thị quá ngắn" }
            guard question.count >= 5, answer.count >= 2 else { return "Câu hỏi hoặc câu trả lời bảo mật quá ngắn" }
        }
        return nil
    }

    static func chat(conversation: String, recipient: String, text: String) -> String? {
        guard validatedSnowflake(conversation) != nil else { return "Conversation ID không hợp lệ" }
        guard validatedSnowflake(recipient) != nil else { return "Recipient ID không hợp lệ" }
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return "Tin nhắn không được để trống" }
        return text.count > 16_384 ? "Tin nhắn vượt quá 16384 ký tự" : nil
    }
}

struct SecretConversationRequest:Codable{let conversation_id:String}
struct EnableSecretRequest:Codable{let conversation_id:String;let kind:String;let member_ids:[String]}
struct SecretPolicy:Codable{let conversation_id:String;let kind,suite:String;let epoch:Int64}
struct CoreBundle:Codable{let user_id,device_id:String;let x25519_public,ml_kem_768_public:[UInt8];let suites:[String]}
struct RegisterSecretBundle:Codable{let suite:String;let x25519_public,ml_kem_768_public:[UInt8]}
struct ServerBundle:Codable{let user_id: String; let device_id: UUID;let suite:String;let x25519_public,ml_kem_768_public:[UInt8]}
struct SessionEnvelope:Codable{let suite,recipient_device_id:String;let ephemeral_x25519_public,ml_kem_ciphertext,transcript_hash:[UInt8]}
struct WrappedSenderKey:Codable{let recipient_device_id:String;let envelope:SessionEnvelope;let nonce,ciphertext:[UInt8];let epoch,generation:UInt64}
struct PublishKeyPacket:Codable{let recipient_device_id:UUID;let packet:WrappedSenderKey}
struct PublishKeysRequest:Codable{let conversation_id:String;let epoch:Int64;let packets:[PublishKeyPacket]}
struct KeyPacket:Codable{let conversation_id:String;let epoch:Int64;let sender_device_id,recipient_device_id:UUID;let packet:WrappedSenderKey;let created_at:String}
struct CoreEncryptedMessage:Codable{let conversation_id:String;let epoch:UInt64;let sender_device_id:String;let counter:UInt64;let nonce,ciphertext:[UInt8];let generation:UInt64}
struct SendSecretRequest:Codable{let conversation_id: String; let client_message_id: UUID;let epoch,counter:Int64;let nonce,ciphertext:[UInt8];let generation:Int64}
struct SecretMessage:Codable,Equatable{let id:Int64;let conversation_id:String;let epoch:Int64;let sender_id: String; let sender_device_id, client_message_id: UUID;let counter:Int64;let nonce,ciphertext:[UInt8];let created_at:String;let generation:Int64}
struct SendSecretResponse:Codable{let message:SecretMessage;let deduplicated:Bool}
struct StatusResponse:Codable{let status:String;let epoch:Int64}

func validatedSnowflake(_ value: String) -> String? {
    guard let id = Int64(value), id > 0, String(id) == value else { return nil }
    return value
}
