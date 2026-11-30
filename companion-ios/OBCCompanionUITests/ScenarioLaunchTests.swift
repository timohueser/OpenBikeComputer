import XCTest

/// The Debug app starts with the fixture device and honors an explicit connection override.
final class ScenarioLaunchTests: XCTestCase {
    override func setUp() {
        super.setUp()
        continueAfterFailure = false
    }

    @MainActor
    private func launch(arguments: [String]) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments += arguments
        app.launch()
        return app
    }

    /// The connection argument overrides the scenario's initial link state.
    @MainActor
    func testConnectionOverrideAppliesOnTopOfScenario() {
        let app = launch(arguments: ["-OBCScenario", "happyPath", "-OBCConnection", "outOfRange"])
        let tag = app.staticTexts["mockConnectionTag"]
        XCTAssertTrue(tag.waitForExistence(timeout: 10))
        XCTAssertEqual(tag.label, "outOfRange")
    }

    /// An argument-free launch shows the fixture device's name in the Library.
    @MainActor
    func testHappyPathServesTheFixtureDevice() {
        let app = launch(arguments: [])
        let device = app.descendants(matching: .any)["topbar.device"].firstMatch
        let named = NSPredicate(format: "label BEGINSWITH 'Trailhead,'")
        wait(for: [expectation(for: named, evaluatedWith: device)], timeout: 10)
    }
}
