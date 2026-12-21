import CoreLocation
import XCTest

@MainActor
final class NextFlows: XCTestCase {
    let app = XCUIApplication()

    private func launch() {
        continueAfterFailure = false
        app.launchArguments = ["-OBCExamples", "-Transient", UUID().uuidString, "-demoRecord", "YES", "-sport", "gravel"]
        app.launch()
    }

    private func element(_ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func tap(_ id: String, file: StaticString = #filePath, line: UInt = #line) {
        let target = element(id)
        XCTAssertTrue(target.exists || target.waitForExistence(timeout: 6), "Missing \(id)", file: file, line: line)
        target.tap()
    }

    private func capture(_ name: String, showing id: String? = nil) {
        if let id { XCTAssertTrue(element(id).waitForExistence(timeout: 5), "Missing \(id)") }
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    #if targetEnvironment(simulator)
    func testFirstLaunchAndPhoneGPS() {
        continueAfterFailure = false
        let device = XCUIDevice.shared
        let previous = device.location
        defer { device.location = previous }
        func simulate(_ latitude: Double) {
            device.location = XCUILocation(location: CLLocation(
                coordinate: .init(latitude: latitude, longitude: 8.245),
                altitude: 472, horizontalAccuracy: 5, verticalAccuracy: 5, timestamp: Date()))
        }
        simulate(46.895)
        app.launchArguments = ["-Transient", UUID().uuidString]
        app.launch()
        capture("Welcome", showing: "Where to?")
        tap("tab.Library")
        tap("Activities")
        tap("Go to Record")
        tap("Hiking")
        tap("record.start")
        let permission = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow Once"]
        if permission.waitForExistence(timeout: 4) { permission.tap() }
        XCTAssertTrue(element("GPS").waitForExistence(timeout: 9))
        simulate(46.896)
        XCTAssertTrue(app.staticTexts["0.11"].waitForExistence(timeout: 6))
        XCTAssertFalse(app.alerts["Location"].exists)
        tap("record.pause")
        tap("record.finish")
        capture("Hike", showing: "Review hike")
        let save = element("hold.save")
        XCTAssertTrue(save.isEnabled)
        save.press(forDuration: 0.8)
        XCTAssertTrue(element("Splits").waitForExistence(timeout: 5))
    }
    #endif

    func testHomeAndLibrary() {
        launch()
        tap("stats.ride")
        tap("measure.1")
        capture("Statistics")
        tap("On foot")
        tap("Back")
        tap("Settings")
        capture("Settings", showing: "Back")
        tap("Back")
        tap("home.device")
        capture("Device", showing: "Back")
        tap("Back")
        tap("home.sync")
        XCTAssertTrue(element("home.sync").waitForNonExistence(timeout: 6))
        tap("tab.Library")
        capture("Library", showing: "Filter and sort")
        tap("Filter and sort")
        tap("Hiking")
        XCTAssertFalse(app.buttons["MTB"].exists)
        tap("Show results")
        tap("Activities")
        capture("Activities", showing: "Filter and sort")
    }

    func testNewPlanSurvivesRelaunch() {
        launch()
        tap("New route")
        XCTAssertTrue(element("Choose your start").waitForExistence(timeout: 5))
        app.coordinate(withNormalizedOffset: .init(dx: 0.43, dy: 0.33)).tap()
        tap("Start here")
        app.coordinate(withNormalizedOffset: .init(dx: 0.38, dy: 0.43)).tap()
        capture("Choice", showing: "Finish here")
        tap("Finish here")
        XCTAssertTrue(element("Finding a route…").waitForNonExistence(timeout: 25))
        capture("Calculated")
        tap("planner.save")
        let save = app.buttons.matching(NSPredicate(format: "label == 'Save' AND identifier != 'planner.save'")).firstMatch
        XCTAssertTrue(save.waitForExistence(timeout: 5))
        save.tap()
        tap("Save to Library")
        XCTAssertTrue(element("Saved to Library").waitForExistence(timeout: 4))
        tap("tab.Home")
        let first = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'row.'")).firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: 5))
        let saved = first.identifier
        XCTAssertFalse(saved.hasPrefix("row.sample-"))
        app.terminate()
        app.launch()
        tap(saved)
        tap("Resume plan")
        tap("Waypoints")
        capture("Reopened", showing: "Waypoints")
        XCTAssertTrue(element("planner.save").label.contains("Saved"))
    }

    func testRouteAndPlanner() {
        launch()
        tap("row.sample-main")
        capture("Route", showing: "Resume plan")
        tap("Surface")
        tap("Stops")
        tap("TrailView shots")
        tap("Next")
        tap("Back")
        tap("Resume plan")
        tap("Waypoints")
        capture("Stops", showing: "Waypoints")
        tap("Profile")
        capture("Planner", showing: "planner.search")
        tap("planner.search")
        let query = element("planner.query")
        XCTAssertTrue(query.waitForExistence(timeout: 4))
        query.typeText("Lungern")
        capture("Search", showing: "search.result.0")
        tap("search.result.0")
        capture("Insert", showing: "Shape")
        tap("Cancel")
        tap("Fit route")
        tap("TrailView")
        capture("Terrain", showing: "Toggle route")
        tap("Back")
    }

    func testRecordAndSave() {
        launch()
        tap("tab.Record")
        tap("Hiking")
        XCTAssertTrue(element("Ready to hike?").exists)
        tap("Gravel")
        capture("Ready", showing: "record.start")
        tap("record.start")
        tap("record.data")
        capture("LiveData", showing: "record.data")
        tap("record.data")
        tap("tab.Library")
        tap("tab.Record")
        capture("Live", showing: "record.pause")
        tap("record.pause")
        tap("record.finish")
        capture("Review", showing: "hold.save")
        let save = element("hold.save")
        save.tap()
        XCTAssertTrue(element("hold.discard").exists)
        save.press(forDuration: 0.8)
        XCTAssertTrue(element("Splits").waitForExistence(timeout: 5))
        tap("tab.Home")
        capture("Saved", showing: "home.latest")
    }

    func testDiscardRequiresHold() {
        launch()
        tap("tab.Record")
        tap("record.start")
        tap("record.pause")
        tap("record.finish")
        let discard = element("hold.discard")
        XCTAssertTrue(discard.waitForExistence(timeout: 4))
        discard.press(forDuration: 0.14)
        XCTAssertTrue(element("hold.save").exists)
        discard.press(forDuration: 0.8)
        XCTAssertTrue(element("record.start").waitForExistence(timeout: 4))
    }
}
