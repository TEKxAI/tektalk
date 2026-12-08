import Foundation

@MainActor final class SessionStore: ObservableObject {
    @Published var tokens: Tokens?
    @Published var mode: AuthMode = .login
    @Published var challenge: UUID?
    @Published var challengeQuestion = ""
    @Published var error = ""
    @Published var busy = false
    let api = APIClient()
    private var secret: SecretChatService?
    func secretChat() throws -> SecretChatService {
        if let secret { return secret }; guard let tokens else { throw URLError(.userAuthenticationRequired) }
        let created = try SecretChatService(tokens: tokens, api: api); secret = created; return created
    }

    func logout() { secret = nil; tokens = nil; challenge = nil; mode = .login }
}
