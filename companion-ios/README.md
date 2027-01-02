# iOS companion

The iPhone app. Home shows the latest ride, the year in numbers and the saved routes, and the planner makes a route.
Record records a ride with the phone. TrailView shows the land around a place or a ride.
The gear on Home opens the settings, and the device has its page there: it pairs, sends routes, gets rides and updates the firmware.
The pages for the list of rides and for signed routes are still to come.

The app does not define the wire format: [`specs/ble-interface.md`](../specs/ble-interface.md)
does, and [`OBCProtocol.md`](OBCProtocol.md) records the iOS-side choices. The same Xcode
project also holds `OBCDevice`, a development shell that runs the firmware on a phone; its
sources are in [`sim/phone/app`](../sim/phone/app/README.md) and it links nothing from OBCKit.

## Where to start

| Path | What |
| --- | --- |
| `OBCCompanion/` | The composition root: it makes the library and the planner. Open `OBCCompanionApp.swift`. |
| `Packages/OBCKit/` | The Swift package with the screens, the domain, the transport and the planner client. `Package.swift` lists the targets. |
| `store-client/` | The companion's C interface to the Rust v4 store client, packaged in `OBCHost`. |
| [`PlannerNative/`](PlannerNative/README.md) | Routing through `planner-service`, and the PMTiles reader. |
| [`PlannerSearch/`](PlannerSearch/README.md) | The search runtime of `planner/search`, in JavaScriptCore. |
| [`WebAssets/`](WebAssets/README.md) | `prepare.mjs` writes the map styles, the layer pictures, the colours, the icons and the typefaces from the web planner sources. `search.ts` packs its search bar for the app. |
| `Packages/OBCKit/Sources/OBCUI/Resources/Pictures/` | The picture of the first start: the view `rigi-kulm` of [`home-views.json`](../builder/web/src/lib/trailview/home-views.json) in its evening slot, rendered upright by the TrailView still function at 1320 × 2400 with heading 232 and pitch −10. `StartCaption` holds its credits. |
| `project.yml`, `project.local.yml` | The XcodeGen project and the personal signing team. |

The app links two Rust libraries, `OBCHost` (`sim/phone/host`) and `planner-service`
(`planner/service`), and bundles the JavaScript search of `planner/search`.

## Setup and build

Install Xcode 26.x, an iOS simulator runtime, XcodeGen, Node.js 22 or later and the Rust
toolchain.

```sh
obc ios-host --sim-only        # pack OBCHost.xcframework; Xcode needs it before it plans a build
cd companion-ios
xcodegen generate              # then use the OBCCompanion scheme
```

`obc ios-companion` builds Release with real Bluetooth and installs it on the paired iPhone;
`obc ios-device` does the same for `OBCDevice`. XcodeGen runs `npm ci` for the web
assets and the search runtime, and `tools/build-trailview-ios.sh`, which packs TrailView into `target/TrailView` and needs
`wasm-pack`. Run that script again after a change of the engine. The build phases compile `planner-service` for the selected iOS target.

## Test

```sh
obc ios-host --mac-only
npm ci --prefix companion-ios/WebAssets
cd companion-ios/Packages/OBCKit
swift test --disable-keychain --disable-netrc
```

CI runs the package tests with `xcodebuild` (suite `swift.obckit-host`), the Debug simulator
build and the `OBCDevice` build on each pull request. Each Monday, `test-weekly.yml` runs the
Release simulator build.
`tools/testing/suites.toml` has the exact commands. All iOS suites run on macOS only.

The simulator has no Bluetooth. Launch the Debug app with `-device happyPath`, or another case of
`Scenario` in `OBCMock`, for a pretend device near the phone.

## TrailView

`OBCUI/TrailView` shows the engine of the web planner. The app carries the page `builder/web/trailview-app.html`, and only
the data of the land comes from the network. `TrailScene` holds what the page says and calls its functions; the keys, the
card of the light and the heights are SwiftUI. `frame/fingers.ts` of the engine hears one finger and two; the stick and the
lever are SwiftUI, so each thumb has its own.

- WebGPU needs a secure context, which a file or a custom scheme is not. `PageServer` serves the packed folder on
  `127.0.0.1` while TrailView is open. The port is fixed, because the browser keeps its caches for each address.
- The simulator has no WebGPU adapter: the page stops there with "TrailView cannot use the graphics of this iPhone".
  Check the picture on an iPhone, and the page in a desktop browser with `opening` set by hand.
- iOS ends a page that takes too much memory. The engine runs in its `phone` tier, whose caps are in
  `builder/web/src/lib/trailview/budget.ts`.

## Local planner data

`-OBCPlannerCatalog URL` gives a Debug build another planner catalogue, such as the one that
`obc data serve` prints. It changes only the online source: installed offline maps come first
(`LocalFirstPlanner`), and offline downloads use the downloads service of the active release.
On a device, accept the Local Network alert (Settings › Privacy & Security › Local Network).

## Conventions

- Colours, type, icons, keys and animation curves come from `OBCUI/Look`, which reads the tokens
  of the web planner. Do not add one-off colours or chrome metrics. The app starts in the light
  appearance (`UIUserInterfaceStyle` in `project.yml`).
- A plain drag moves the map, and a point comes free after a press. Haptics mark only a point
  that comes free or lands and a list row that changes place.
- A name is edited where it stands (`NameField`), never in a dialog. The drawer has fixed heights:
  a longer list scrolls in it.
- Copy stays English-only until localization is a complete feature.
- Swift 6, async/await, `AsyncStream` and `@Observable` view models.
- Decode formats at the edges into canonical domain models. Persist canonical models, never
  transport bytes.
- Surface a failed device write, or reconcile it on reconnect. Do not hide it with `try?`.
- Store and cancel open-ended stream tasks; capture `self` weakly and unwrap inside the loop.
- New test suites use Swift Testing. Migrate an XCTest suite only when you rewrite most of it.
- One feature per folder under `OBCUI`.

## Gotchas

- `project.yml` is the source of truth. The `.xcodeproj` is generated and ignored: run
  `xcodegen generate` after a clone and after each edit, and never commit the pbxproj.
- Xcode resolves `OBCHost.xcframework` before any script phase runs. Run `obc ios-host` once
  before the first build. The package tests need the macOS slice (`--mac-only`).
- There is no Intel simulator slice.
- `swift test` on a Mac does not compile the code behind `#if os(iOS)`: build the app too. CI
  pins its Xcode (`DEVELOPER_DIR` in `ci.yml`), and a newer Xcode accepts code that it refuses,
  such as a closure that uses a property before a local of the same name.
- An index of symbol references does not see synthesized `Codable`: stored fields and
  `CodingKeys` look unused, and cutting them changes a file format with no compile error. Only
  the tests against the shared vectors show it.
- `project.local.yml` is tracked with an empty team. For a phone build, set your team; the
  header of the file says how to keep the edit out of git.
- The app has no Associated Domains entitlement, because a personal team cannot sign it. A
  pairing link then opens the browser, not the app. A paid team adds the entitlement of
  `specs/ble-interface.md` §9.6 to `project.yml`.
- The map styles, `poi-kinds.json` and `contract.json` under `OBCUI/Resources/Map/`, and the
  colours, icons and fonts under `Resources/Look/`, are generated and ignored. Edit the web
  planner sources (`builder/web/src/lib/planner/`) and the place categories
  (`planner/search/place-kinds.json`). The ids and names in `PlaceCategory.swift` are a hand copy
  of that table: a new category goes there and into one of the `groups` of the table. No test
  compares the names. A category without query kinds is lit on the map's own places, not searched.
- The words of the search (its slots, what a sentence means, what a suggestion completes) are the
  code of the web planner: `SearchWords` calls it in JavaScriptCore. Change the rule there, and only
  the screen here. The service refuses an exact map view with a suggestion, so `search.ts` rounds it.
- MapLibre stops drawing in a view with opacity 0, and what it loads meanwhile never shows. So
  the hidden planner page keeps an opacity of 1 %, and the open page covers it.
- The Rust store client builds and decodes the v4 frames; Swift checks only the record framing.
- Each request of `OBCPlanner` goes through `retryingRefusals`
  (`Packages/OBCKit/Sources/OBCPlanner/Refusal.swift`): a 429 or 503 waits as `Retry-After`
  says, else 1, 2, 4 and 8 s, the rule of the web app. The waits outlast a 10 s block of the
  Cloudflare rate rule, which has no `Retry-After`. Pass only a request that is safe to repeat.
  The map tiles do not go through it: `MapTilesProtocol` answers MapLibre from the packs of
  the release, or from an installed offline map.
- URLSession resume data is good for one task, so only the first try of an offline download
  uses it.
- An offline map reads its objects from the pool that `bundle.json` names (`objects_url`), and
  only the files of the download service from its job. The app reads one bundle format, so a new
  one ships with the follower.

## Decisions

- View models depend on small capability protocols of `OBCTransport`, so the same screens run
  on CoreBluetooth and on the deterministic mock. Use the aggregate `DeviceTransport` only for
  aggregate consumers and for the wiring in the composition root.
- CoreBluetooth stays inside `OBCTransport/BLE/`, and the app entry point does not import it.
  Tests hold both (`testCoreBluetoothConfinedToTheBLEFolder`,
  `testAppCompositionRootNeverImportsCoreBluetooth`).
- `OBCMock` is all inside `#if DEBUG`. The tests use it, and the Debug app with a pretend device.
- A route that the rider sends stays wanted: it goes to the device at the next visit, and again after a change.
  Rides come at each visit. `DeviceSession` is one visit after another, and it owns both.
- The device takes the settings marked `ble_writable` in the firmware from a phone, all in one object.
- `PlannerDataSource` supplies one release for maps, search, routes and viewport layers, and
  `Shell` gets it from the composition root. `OfflinePlanner` connects installed releases to
  native routing, search and map files.
- A firmware install request names the receipt of its upload (store, object and revision), so
  the device confirms that exact package. A lost receipt needs a fresh upload, and the app never
  resends an install request whose reply was lost: the rider checks the device.
- OBCKit declares macOS only so that host tooling can compile and test it. The app is
  iPhone-only.
- Personal signing stays out of git, so a fresh clone builds for the simulator with no setup.
