import XCTest
@testable import ByobotKit

/// Which AI you have, and how byobot opens it.
final class AssistantTests: XCTestCase {
    private func app(_ name: String, _ access: String = "write", used: String? = nil) throws -> ConnectedApp {
        let used = used.map { "\"\($0)\"" } ?? "null"
        return try JSONDecoder().decode(ConnectedApp.self, from: Data("""
            {"id": "\(name)", "name": "\(name)", "access": "\(access)", "approved_at": "2026-12-01T00:00:00Z", "used_at": \(used), "this": false}
            """.utf8))
    }

    func testItIsTheOneYouUsedLastThatMayWrite() throws {
        XCTAssertNil(Assistant(of: [try app("Example iPhone", "sync", used: "2026-12-28T00:00:00Z")]))
        let apps = [try app("Claude", used: "2026-12-20T00:00:00Z"), try app("Gemini"),
                    try app("ChatGPT", "read", used: "2026-12-28T00:00:00Z")]
        let last = try XCTUnwrap(Assistant(of: apps))
        XCTAssertEqual([last.name, "\(last.writes)"], ["Claude", "true"])
        let reader = try XCTUnwrap(Assistant(of: [apps[2]]))
        XCTAssertEqual([reader.name, "\(reader.writes)"], ["ChatGPT", "false"])
    }

    func testOnlyAChatAppIsOpened() throws {
        XCTAssertEqual(Assistant.App(named: "Claude"), .claude)
        XCTAssertEqual(Assistant.App(named: "ChatGPT (web)"), .chatGPT)
        for name in ["Claude Code (byobot)", "gemini-cli", "Claudette", "Example coach"] {
            XCTAssertNil(Assistant.App(named: name), name)
        }
        XCTAssertEqual(Assistant(of: [try app("Example coach")])?.name, "Example coach")
    }

    func testTheLinksHoldWhatToSayAndTheAddress() {
        XCTAssertEqual(Assistant.App.claude.chat(saying: "Make me a plan. 3 days & no run").absoluteString,
                       "https://claude.ai/new?q=Make%20me%20a%20plan.%203%20days%20%26%20no%20run")
        XCTAssertEqual(Assistant.App.gemini.chat(saying: "Make me a plan").absoluteString, "https://gemini.google.com/app")
        XCTAssertEqual(Assistant.claudeConnector(for: "https://byobot.example.com/mcp")?.absoluteString,
                       "https://claude.ai/customize/connectors?modal=add-custom-connector&connectorName=byobot&connectorUrl=https://byobot.example.com/mcp")
    }
}
