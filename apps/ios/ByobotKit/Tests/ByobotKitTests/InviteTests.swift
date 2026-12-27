import Foundation
import XCTest
@testable import ByobotKit

final class InviteTests: XCTestCase {
    private let code = "Example-code_0123456789abcdefghijklmnopqrst"

    func testAnInviteIsReadFromItsLinkAMessageOrItsPage() throws {
        let link = "https://byobot.example.com/invite/\(code)"
        for text in [link, "Come train with me on byobot\n\(link)", link + "?here", " \(link)/ ",
                     "io.github.byobot:/invite?link=https%3A%2F%2Fbyobot.example.com%2Finvite%2F\(code)"] {
            let invite = try XCTUnwrap(Invite(text), text)
            XCTAssertEqual(invite.server, URL(string: "https://byobot.example.com"))
            XCTAssertEqual(invite.link, URL(string: link))
        }
        XCTAssertEqual(Invite("https://localhost:8443/invite/\(code)")?.server, URL(string: "https://localhost:8443"))
        for text in ["", "sam", "https://example.com", "https://example.com/invite/short", "http://example.com/invite/\(code)",
                     "https://example.com/other/\(code)", "io.github.byobot:/signin?link=\(link)"] {
            XCTAssertNil(Invite(text), text)
        }
    }

    func testJoiningPicksANameThenMakesAKeyAndSendsItBack() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [SyncTests.Stub.self]
        let session = URLSession(configuration: config)
        let invite = try XCTUnwrap(Invite("https://example.com/invite/\(code)"))
        typealias Stub = SyncTests.Stub

        (Stub.status, Stub.body) = (200, #"{"gives":"first","username":null,"fixed":false,"server_name":null,"asks_email":true}"#)
        let standing = try await invite.standing(session: session)
        XCTAssertTrue(standing.isInvite && standing.asksEmail && !standing.fixed)
        XCTAssertEqual(Stub.last?.url?.path, "/key/\(code)")
        XCTAssertNil(Stub.last?.value(forHTTPHeaderField: "Authorization"))

        Stub.body = #"{"username":"sam","free":false,"like":"sam_2"}"#
        let pick = try await invite.pick("sam", session: session)
        XCTAssertEqual(pick, Invite.Pick(username: "sam", free: false, like: "sam_2"))
        XCTAssertEqual(Stub.last?.url?.path, "/key/\(code)/username")

        Stub.body = #"{"sign_in_key":"7m2qx-c94ht","made":"m1"}"#
        let key = try await invite.makeKey(email: "sam@example.com", session: session)
        XCTAssertEqual(key.signInKey, "7m2qx-c94ht")
        XCTAssertEqual(Stub.last?.url?.path, "/key/\(code)/new")

        Stub.body = #"{"username":"sam_2"}"#
        try await invite.join(with: key, session: session)
        XCTAssertEqual(Stub.last?.httpMethod, "POST")
        XCTAssertEqual(Stub.last?.url?.path, "/key/\(code)/finish")

        let gone = "this link was used, expired or was replaced by a newer one"
        (Stub.status, Stub.body) = (404, #"{"error":"not_found","message":"\#(gone)"}"#)
        await XCTAssertThrows(Refusal(code: "not_found", message: gone)) { _ = try await invite.standing(session: session) }
    }
}
