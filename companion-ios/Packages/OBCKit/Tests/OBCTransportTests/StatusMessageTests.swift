import Foundation
import XCTest
@testable import OBCTransport

final class StatusMessageTests: XCTestCase {
    func testReadsACommandResult() throws {
        for command: UInt8 in [4, 5, 7] {
            for status in CommandResult.Status.allCases {
                XCTAssertEqual(
                    try StatusMessage(decoding: Data([3, command, status.rawValue, 9])),
                    .commandResult(CommandResult(command: command, status: status, detail: 9))
                )
            }
        }
    }

    func testRetiredAndFutureDiscriminatorsAreIgnorable() throws {
        for discriminator: UInt8 in [1, 2, 4, 5, 0x7F] {
            XCTAssertEqual(
                try StatusMessage(decoding: Data([discriminator, 1, 2, 3])),
                .unknown(discriminator)
            )
        }
    }

    func testRejectsTruncatedAndUnknownCommandStatus() {
        XCTAssertThrowsError(try StatusMessage(decoding: Data())) {
            XCTAssertEqual($0 as? StatusMessageError, .truncated)
        }
        XCTAssertThrowsError(try StatusMessage(decoding: Data([3, 7, 0]))) {
            XCTAssertEqual($0 as? StatusMessageError, .truncated)
        }

        XCTAssertThrowsError(try StatusMessage(decoding: Data([3, 7, 0x7F, 0]))) {
            XCTAssertEqual($0 as? StatusMessageError, .unknownStatus(0x7F))
        }
    }
}
