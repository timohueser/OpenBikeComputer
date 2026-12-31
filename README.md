<div align="center">

# OpenBikeComputer

[![CI](https://img.shields.io/github/actions/workflow/status/timohueser/OpenBikeComputer/ci.yml?branch=develop&style=flat-square&label=CI)](https://github.com/timohueser/OpenBikeComputer/actions/workflows/ci.yml?query=branch%3Adevelop)
[![Software: GPL-3.0-only](https://img.shields.io/badge/software-GPL--3.0--only-3c6e47?style=flat-square)](LICENSE)
[![Hardware: CERN-OHL-S-2.0](https://img.shields.io/badge/hardware-CERN--OHL--S--2.0-d46a28?style=flat-square)](hardware/LICENSE)

**An open-source GPS bike computer for bikepacking, and the tools to plan the trip.**

[Route planner](https://openbikecomputer.com/plan/) ·
[Device demo](https://openbikecomputer.com/#demo) ·
[Documentation](https://openbikecomputer.com/docs/software/architecture/) ·
[Blog](https://openbikecomputer.com/blog/) ·
[Contributing](.github/CONTRIBUTING.md)

[<img src="docs/assets/og-card.png" width="100%" alt="OpenBikeComputer concept render with the device showing an offline map of the Grimsel Pass">](https://openbikecomputer.com/#demo)

</div>

> [!NOTE]
> This project is developed with extensive use of AI coding tools. Don't get out your "AI Slop"
> pitchforks just yet though. Any text you read in the software or documentation that sounds AI
> generated will be replaced once we get closer to releasing this project. The goal is that all
> user-facing text is 100% human-generated!

OpenBikeComputer is three things: a GPS bike computer, a web route planner, and TrailView, a 3D
view of the land along your route. All of it is an active prototype, not a finished product. The
[Blog](https://openbikecomputer.com/blog/) follows the progress.

## The bike computer

The main features and capabilities we are aiming for are the following (roughly in order of importance):
- Reliable and simple map-based tracking and navigation
- Uploading a route should work every time (no BLE connection issues, no unreasonably low limit on point count in GPX files etc.)
- Usable without an account
- Long battery life, ideally 4+ days between recharges, if you need to recharge it should work reliably with dynamo hubs that provide 5V
- Helps you keep your phone in your pocket by providing all the info you frequently check on the bike:
    - POIS (Shops, water sources, campsites etc.) near you and along the route (including opening hours), with the ability to create a route there on the fly
    - And a fun one: Mountain peaks around you (PeakFinder style)

<table>
  <tr>
    <td align="center" width="20%">
      <img src="docs/assets/device/map.webp" width="150" alt="The device follows a route over the offline vector map">
    </td>
    <td align="center" width="20%">
      <img src="docs/assets/device/stats.webp" width="150" alt="The statistics screen shows speed, distance and climb over the route profile">
    </td>
    <td align="center" width="20%">
      <img src="docs/assets/device/climb.webp" width="150" alt="The climb screen shows the gradient profile of the climb the rider is on">
    </td>
    <td align="center" width="20%">
      <img src="docs/assets/device/peak-view.webp" width="150" alt="Peak View shows the Eiger and Mönch from Kleine Scheidegg, with the Eiger's height and distance">
    </td>
    <td align="center" width="20%">
      <img src="docs/assets/device/poi.webp" width="150" alt="A supermarket with its distance, closing time, today's opening hours and an open sign">
    </td>
  </tr>
  <tr>
    <td align="center"><sub>Follow the route.</sub></td>
    <td align="center"><sub>Read your ride data.</sub></td>
    <td align="center"><sub>See the climb ahead.</sub></td>
    <td align="center"><sub>Name the peaks around you.</sub></td>
    <td align="center"><sub>Find a shop, and when it opens.</sub></td>
  </tr>
</table>

<table>
  <tr>
    <td align="center" width="42%">
      <img src="docs/assets/concept/front.webp" alt="Concept render of the enclosure in the Forest colourway, with the clock and battery on the display">
    </td>
    <td align="center" width="58%">
      <img src="docs/assets/concept/colorways.webp" alt="The five colourways under consideration: Petrol, Forest, Wine, Aubergine, and Stealth">
    </td>
  </tr>
  <tr>
    <td align="center"><sub>A concept render of the enclosure.</sub></td>
    <td align="center"><sub>Five colourways under consideration.</sub></td>
  </tr>
</table>

This repository contains all the software and hardware files needed to build the OBC and the goal is to eventually provide kits that allow you to build the OBC yourself. The hardware today is the Nordic nRF54LM20 development kit with a Sharp 240 × 320 reflective memory LCD. The custom PCB and enclosure are in development; KiCad sources are in [`hardware/`](hardware/README.md).

## The route planner

Plan a day ride or a trip of many days, by bike or on foot, at
[openbikecomputer.com/plan](https://openbikecomputer.com/plan/). The map covers Central
Switzerland for now.

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/planner/plan.webp" alt="The planner with a two-day route over the Susten Pass, its nights and its elevation and surface profile">
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/planner/explore.webp" alt="The Explore page with the signposted hikes of Central Switzerland on the map and as a list with TrailView covers">
    </td>
  </tr>
  <tr>
    <td align="center"><sub>Plan a trip with nights, climbs and surfaces.</sub></td>
    <td align="center"><sub>Explore signposted routes.</sub></td>
  </tr>
</table>

## TrailView

Look around before you go: the planner draws the land along your route in 3D, for any date,
time and weather.

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/planner/trailview.webp" alt="TrailView: the Eiger, Mönch and Jungfrau in evening light, seen from above Männlichen">
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/planner/trailview-pass.webp" alt="TrailView: the hairpins of the Grimsel Pass road down to Gletsch, and the valley up to the Furka Pass">
    </td>
  </tr>
  <tr>
    <td align="center"><sub>Eiger, Mönch and Jungfrau from Männlichen.</sub></td>
    <td align="center"><sub>From the Grimsel Pass down to Gletsch, towards the Furka.</sub></td>
  </tr>
</table>

## Try the simulator

The simulator runs the real device application in a desktop window, with the map, route, terrain
and ride data of the Grimsel Pass demo. The [device demo](https://openbikecomputer.com/#demo) runs
the same application in the browser.

Install [Rust](https://rustup.rs/), Git, Python 3.14+, uv 0.8.17+ and just 1.57+:

```sh
git clone https://github.com/timohueser/OpenBikeComputer.git
cd OpenBikeComputer
cargo install just
just sim
```

First builds take a few minutes; fixture downloads are cached. `just --list` lists tasks;
`just --show TASK` shows a recipe. Run `./tools/obc setup` for the `obc` alias and completion.
See the [simulator guide](sim/desktop/README.md) for controls and rendering.

## Roadmap

This is the current direction, not a release schedule.

| Stage | Status |
| --- | --- |
| Device application, offline maps, routing, ride recording | Available in the simulator and browser demo |
| nRF54LM20 development-kit prototype with the 240 × 320 reflective display | Running on hardware |
| Web route planner and TrailView | Online for Central Switzerland |
| Larger map coverage | In development |
| Custom PCB and enclosure | In development |
| iOS companion app | In development |
| Integrated, field-tested bike computer | Next major milestone |
| Reproducible hardware build, assembly, and flashing guide | Planned when the custom hardware is ready |

## Repository layout

| Part | Paths |
| --- | --- |
| The device | `firmware/` (application, rendering, storage, board image, bootloader), `hardware/` (KiCad), `sim/` (desktop and web simulators, replay, benchmarks) |
| The web planner and TrailView | `builder/` (web app, WebAssembly bridges, USB transport), `planner/` (routing and search services), `tune/` (tuning the look of TrailView) |
| The iOS app | `companion-ios/` |
| Maps and data | `host/` (the `obc data` engine, map bakers, test support), `data/` (sources with their licences, regions, targets), `fixtures/` (test scenarios) |
| Shared | `specs/` (formats, protocols, test vectors), `docs/` (site, guide, blog), `tools/` (the `obc` command) |

Each directory has a README. `Cargo.toml` lists the root workspace crates. The
[architecture guide](https://openbikecomputer.com/docs/software/architecture/) explains the boundaries.

## Other open bike computers

OpenBikeComputer is not the only open source bike computer project! Here is a (non-exhaustive) list of some other cool ones this project is inspired by:

- [IceNav](https://github.com/jgauchia/IceNav-v3) — an ESP32-based GPS navigator with multi-GNSS
  support and both rendered and vector offline maps.
- [OpenTrailPaper](https://github.com/RaemondBW/OpenTrailPaper) — an ESP32-S3 e-paper computer
  with offline maps, ride recording, and an iOS companion.
- [Pedal Guru](https://github.com/juliannojungle/pedal.guru) — a work-in-progress bike computer
  project for Raspberry Pi, RP2040, and ESP32 platforms.
- [Pi Zero Bikecomputer](https://github.com/hishizuka/pizero_bikecomputer) — a Raspberry Pi GPS
  and ANT+ computer with offline maps, navigation, and FIT ride logging.
- [bike-computer-32](https://github.com/lspr98/bike-computer-32) — a low-cost ESP32-C3 mini-map
  with offline OpenStreetMap data, GNSS positioning, and GPX track overlays.

## Contributing

Contributions are always welcome! This project is in the very early stages and many things are still a little chaotic and not well documented in many areas. Code is written almost exclusively using AI coding agents, but all the hardware design is fully human-powered. Help on that front would be especially appreciated. Please just get in contact with me if you want to contribute.

Join the Discord Server: [https://discord.gg/k6GbWNrPn ](https://discord.gg/k6GbWNrPn )

## License

Software is available under [GPL-3.0-only](LICENSE), except `host/obc-data`, which is MIT OR
Apache-2.0 and depends on no GPL crate. Hardware design sources are available under
[CERN-OHL-S-2.0](hardware/LICENSE). Third-party notices are in
[the notice file](tools/licenses/THIRD-PARTY.md).
