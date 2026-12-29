// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// The AI that reaches your logbook.
public struct Assistant: Equatable, Sendable {
    /// An AI app byobot can open.
    public enum App: String, CaseIterable, Sendable {
        case claude = "Claude", chatGPT = "ChatGPT", gemini = "Gemini"

        /// The app an AI called `name` is, if byobot can open it there. A coding agent isn't one of these.
        init?(named name: String) {
            let words = Set(name.lowercased().split { !$0.isLetter })
            guard words.isDisjoint(with: ["code", "cli"]),
                  let app = Self.allCases.first(where: { words.contains(Substring($0.rawValue.lowercased())) }) else { return nil }
            self = app
        }

        /// Whether its link can hold what to say.
        public var takesMessage: Bool { self != .gemini }

        public var home: URL {
            switch self {
            case .claude: URL(string: "https://claude.ai/")!
            case .chatGPT: URL(string: "https://chatgpt.com/")!
            case .gemini: URL(string: "https://gemini.google.com/app")!
            }
        }

        /// A new chat in it, with `message` ready to send if it takes one.
        public func chat(saying message: String) -> URL {
            guard takesMessage else { return home }
            return (self == .claude ? home.appending(path: "new") : home).appending(queryItems: [URLQueryItem(name: "q", value: message)])
        }
    }

    public let name: String
    public let app: App?
    /// You let it change your logbook, not only read it.
    public let writes: Bool

    /// The one of `apps` you used last, first among those that may write. Nil when only phones are signed in.
    public init?(of apps: [ConnectedApp]) {
        let agents = apps.filter { $0.access != .sync }
        let writers = agents.filter { $0.access == .write }
        guard let last = (writers.isEmpty ? agents : writers).max(by: { ($0.usedAt ?? $0.approvedAt) < ($1.usedAt ?? $1.approvedAt) })
        else { return nil }
        app = App(named: last.name)
        name = app?.rawValue ?? last.name
        writes = last.access == .write
    }

    /// Claude's page to add byobot at `address`, filled in.
    public static func claudeConnector(for address: String) -> URL? {
        var link = URLComponents(string: "https://claude.ai/customize/connectors")
        link?.queryItems = [URLQueryItem(name: "modal", value: "add-custom-connector"),
                            URLQueryItem(name: "connectorName", value: "byobot"),
                            URLQueryItem(name: "connectorUrl", value: address)]
        return link?.url
    }
}
