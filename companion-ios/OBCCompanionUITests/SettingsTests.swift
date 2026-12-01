import XCTest

/// Settings reached from the top-bar gear, the device rename showing across the app, and the
/// forget returning to the unpaired prompt. The model logic is host-tested in `SettingsModelTests`;
/// this proves the wiring from gear to screen to alerts to app state.
final class SettingsTests: XCTestCase {
    override func setUp() {
        super.setUp()
        continueAfterFailure = false
    }

    @MainActor
    private func launch(scenario: String = "happyPath") -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments += ["-OBCScenario", scenario]
        app.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()
        return app
    }

    @MainActor
    private func snap(_ app: XCUIApplication, _ name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    /// The screen id sits on a `ScrollView`, so query descendants.
    @MainActor
    private func openSettings(_ app: XCUIApplication) {
        XCTAssertTrue(app.otherElements["main.screen"].waitForExistence(timeout: 10), "main missing")
        app.buttons["topbar.settings"].tap()
        let screen = app.descendants(matching: .any)["settings.screen"]
        XCTAssertTrue(screen.waitForExistence(timeout: 5), "settings screen missing")
    }

    /// Every group renders. The screen scrolls past a fold, so reveal the lower groups before
    /// asserting them.
    @MainActor
    func testSettingsShowsTheFourDesignGroups() {
        let app = launch()
        openSettings(app)

        XCTAssertTrue(app.staticTexts["Trailhead"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Connected · 82%"].waitForExistence(timeout: 5),
                      "device status line missing")
        XCTAssertTrue(app.staticTexts["Rename device"].exists)
        XCTAssertTrue(app.staticTexts["Forget device"].exists)
        snap(app, "G-settings")

        // Each lower group scrolls off the top as the next comes up, so assert each as it appears.
        reveal(app, "Update firmware")
        reveal(app, "Documentation")
        reveal(app, "OpenBikeComputer on GitHub")
        reveal(app, "No account. No subscription. No cloud.")
    }

    /// Swipe up until the labelled row enters the tree, then assert it.
    @MainActor
    private func reveal(_ app: XCUIApplication, _ label: String) {
        let element = app.staticTexts[label]
        for _ in 0..<6 where !element.exists { app.swipeUp(velocity: .fast) }
        XCTAssertTrue(element.exists, "\(label) row missing")
    }

    @MainActor
    func testBundledNoticesOpenFromSettings() {
        let app = launch()
        openSettings(app)
        reveal(app, "Acknowledgements")
        app.buttons["settings.acknowledgements"].tap()
        for (title, content) in [("Native libraries", "Third-party licences"),
                                 ("Planner search", "OpenBikeComputer native search"),
                                 ("MapLibre", "BSD 2-Clause License")] {
            app.buttons[title].tap()
            let text = app.textViews["acknowledgements.text"]
            XCTAssertTrue(text.waitForExistence(timeout: 5), "\(title) notice missing")
            XCTAssertTrue((text.value as? String)?.contains(content) == true, "\(title) notice has wrong contents")
            app.navigationBars.buttons.firstMatch.tap()
        }
    }

    /// Rename through the rename sheet; the new name shows in Settings and on the main top bar.
    @MainActor
    func testRenameDeviceShowsAcrossTheApp() {
        let app = launch()
        openSettings(app)

        app.staticTexts["Rename device"].tap()
        let field = app.textFields["rename.field"]
        XCTAssertTrue(field.waitForExistence(timeout: 5), "H3 rename sheet missing")
        snap(app, "H3-rename-device")

        field.tap()
        field.clearText()
        field.typeText("Summit")
        app.buttons["rename.save"].tap()

        XCTAssertTrue(app.staticTexts["Summit"].waitForExistence(timeout: 5),
                      "settings kept the old name")

        app.navigationBars.buttons.firstMatch.tap()  // back to the main screen
        XCTAssertTrue(app.otherElements["main.screen"].waitForExistence(timeout: 5))
        // The top bar is one VoiceOver stop that leads with the name: "Summit, connected, …".
        let device = app.descendants(matching: .any)["topbar.device"].firstMatch
        let renamed = NSPredicate(format: "label BEGINSWITH 'Summit,'")
        XCTAssertEqual(
            XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: renamed, object: device)], timeout: 5),
            .completed, "top bar kept the old name: \(device.label)")
    }

    /// Forget confirms with the reassurance copy, then offers setup from Welcome.
    @MainActor
    func testForgetDeviceConfirmsThenReturnsToPairing() {
        let app = launch()
        openSettings(app)

        app.staticTexts["Forget device"].tap()
        // By identifier: the row shares the "Forget device" label.
        let confirm = app.buttons["confirm.action.0"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 5), "H2 confirm missing")
        XCTAssertTrue(
            app.staticTexts["You'll pair again to use it. Your routes and rides stay on this phone."]
                .exists,
            "H2 reassurance copy missing")
        snap(app, "H2-forget-confirm")
        confirm.tap()

        XCTAssertTrue(app.staticTexts["onboarding.welcomeTitle"].waitForExistence(timeout: 10),
                      "forget should return to Welcome")
        app.buttons["onboarding.getStarted"].tap()
        XCTAssertTrue(app.staticTexts["onboarding.switchOnTitle"].waitForExistence(timeout: 10),
                      "the rider must be able to set up an OBC again")
        snap(app, "H2-after-forget-D1")
    }

    /// Cancelling the forget keeps the bond: still on Settings, still bonded.
    @MainActor
    func testForgetCancelKeepsEverything() {
        let app = launch()
        openSettings(app)

        app.staticTexts["Forget device"].tap()
        XCTAssertTrue(app.buttons["confirm.action.0"].waitForExistence(timeout: 5))
        app.buttons["confirm.cancel"].tap()

        XCTAssertTrue(app.descendants(matching: .any)["settings.screen"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Trailhead"].exists)
    }
}
