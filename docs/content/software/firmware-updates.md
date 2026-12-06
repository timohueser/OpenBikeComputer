---
title: Firmware updates
description: How a firmware package is released, delivered, validated, installed, and rolled back.
---

# Firmware updates

The device has one application slot and a small bootloader, and the update design reserves storage
for the previous image. An update package uses the [OBCU format](src:specs/obcu-update.md) and is
stored as an ordinary object on the card.

Uploading a package does not install it. Installation is a separate, explicit step, and the rider
takes it on the device: the System menu checks the staged package and asks for a confirmation
before anything is armed. The install request the link carries is a second route to the same arm,
and the current [board policy](src:firmware/obc-fw-nrf54l/src/flat_store.rs) refuses it, because a
client must not be able to reboot a bike computer that nobody is holding.

## The trust model

<figure class="fig">
<div class="diagram-scroll" role="region" aria-label="Diagram; scroll horizontally to see all content" tabindex="0" style="--diagram-width: 720px">
<img src="../../assets/diagrams/software-firmware-updates-01.svg" alt="A confirmed install moves Idle to Armed. Installation verifies and flashes the image, then starts Trial. Confirmation returns to Idle; an unconfirmed trial restores an available rollback image." data-inline-svg>
</div>
<div class="diagram-hint" aria-hidden="true">Scroll horizontally to see the full diagram.</div>
<figcaption>The state transitions describe the install contract and bootloader. The rider's confirmation on the device is what starts this flow.</figcaption>
</figure>

The chain is built so that every failure has one safe answer:

- The device verifies the package structure, the image CRC, the signature, and the version before
  it arms anything.
- It refuses to install while a ride is recording, when the battery is too low, or until a new
  firmware has proved itself.
- The device saves the running image before it writes the boot handoff.
- The bootloader verifies the whole staged image before it erases the application.
- A power loss during installation leaves the state armed, and the next boot finishes the install.
- The bootloader counts the boots since the firmware last proved itself, and a watchdog runs on
  every boot. Firmware proves itself after ten minutes on screen; a restart the rider asks for
  does not count.
- A panel that stops drawing in a ride, or a card lost for five minutes, gets one automatic
  restart. It does not restart by itself again until the firmware has proved itself or the rider
  restarted it. A panel that is still dead after it leaves the ride recording without a screen; a
  card that is still gone leaves the card fault screen.
- A new image that fails three boots in a row is rolled back to its snapshot, which starts in safe
  mode. Without one, the bootloader keeps the installed image.
- After three failed boots in a row the application opens safe mode. After a fourth, the
  bootloader restores the previous firmware if the card still holds it, and that firmware starts
  in safe mode too. After that it waits, blinking its light every 24 seconds, and tries again
  after about an hour.
- Every write of the application is counted in the boot-state page. After eight, the bootloader
  waits instead of writing again.
- A blank or invalid boot-state page means idle, and the bootloader starts the current
  application.

If the card cannot be read before the bootloader writes the application, it retries for about a
minute and then starts the old image. After a write has started there is no old image to fall back
to, so it waits and tries again at the next boot.

## Safe mode

Safe mode is a short list on the device. At the top it names the cause (three crashes, an update
reverted, an older firmware that could not be read, or Back held while the device started), a code
such as `C4` and the running firmware. The code is the cause's letter and the number of boots
counted. The bootloader tells the application what it just did, so the cause is never a guess.
Below are the ways out:

- **Restart** starts the running firmware again in normal mode.
- **Previous**, held, starts the older firmware the device still keeps, when there is one and the
  card is in.

The last row shows the computer: no cable, connected, or a map arriving, with its progress. Safe
mode starts only the display, the card and USB, so a computer can replace a map that crashes the
device. While a computer sends anything the two ways out are greyed out. Safe mode itself never
counts as a proven boot: a crash in it counts on, and a new firmware that is never kept is still
rolled back. To open it on purpose, hold Back while the device starts.

## Package validation

The package carries a CRC for integrity and an Ed25519 signature for authenticity. The signed
message covers a context string, the version, the image length, and the image, so a package cannot
be replayed as a different version. The application verifies the signature before it arms; the
bootloader verifies the image CRC before it erases. See the
[OBCU specification](src:specs/obcu-update.md).

## Release publication

Packages are wrapped and signed with [`obc-mkimage`](src:host/obc-mkimage). The clients read
a small manifest at the update service to find the current version, its size,
and its digest; there are two channels, stable and prerelease, and the path of a published package
never changes.

## How a package arrives

<figure class="fig">
<div class="diagram-scroll" role="region" aria-label="Diagram; scroll horizontally to see all content" tabindex="0" style="--diagram-width: 720px">
<img src="../../assets/diagrams/software-firmware-updates-02.svg" alt="The companion or the web app can upload a package with PUT. The rider then confirms the install on the device." data-inline-svg>
</div>
<div class="diagram-hint" aria-hidden="true">Scroll horizontally to see the full diagram.</div>
<figcaption>Release clients stage an update package. The install itself starts on the device.</figcaption>
</figure>

The companion app uploads a package over Bluetooth, and it can also upload a local file. The web
app uploads a published package over USB from its Device page. The card is not user-accessible, so a computer cannot copy a
package onto it directly.

Both clients check the package header, the CRCs, and the size before they upload, and check the
manifest size and digest for a published package. They do not verify the signature: the device owns
the trusted key, and a check on the client would prove nothing about the device.

A client offers only a strictly newer release, and offers nothing for a development build whose
version is not a release version. After the upload it sends the arm request, naming the staged
object and its revision. The board refuses that request today and the rider confirms the install on
the device instead. The device checks the structure, the CRC and the signature before it arms, shows
the running and the staged version side by side, and refuses to arm while a ride is recording.

## The chain, layer by layer

| Check | Performed by | Purpose |
|---|---|---|
| HTTPS | client | authenticates the update service |
| Manifest size and digest | client | detects a wrong or incomplete download |
| Install confirmation | rider, on the device | authorizes the install |
| Signature | device application | authenticates the package |
| Version monotonicity | device application | prevents downgrade and reinstall |
| Image CRC | application and bootloader | detects storage or transfer corruption |
| Ten minutes running | new application | proves the new image works |

The signature is the load-bearing check, and it does not depend on the download server: a
compromised server cannot produce an accepted package without the signing key. The manifest digest
detects a bad download and nothing more, because the manifest and the package come from the same
service.

## RRAM layout

<figure class="fig">
<div class="diagram-scroll" role="region" aria-label="Diagram; scroll horizontally to see all content" tabindex="0" style="--diagram-width: 720px">
<img src="../../assets/diagrams/software-firmware-updates-03.svg" alt="The main RRAM ribbon shows a 32 KiB bootloader, 1976 KiB application and small tail regions to scale. The final 28 KiB expands into a 20 KiB sEMMC stage, 4 KiB boot-state page and 4 KiB settings page. The card separately holds update and rollback objects." data-inline-svg>
</div>
<div class="diagram-hint" aria-hidden="true">Scroll horizontally to see the full diagram.</div>
<figcaption>Both RRAM strips are proportional within their own scales. The enlarged tail makes the small regions readable; the card objects have variable sizes.</figcaption>
</figure>

The bootloader has no filesystem, no radio, no display driver, and no asynchronous executor. It
uses blocking storage and RRAM operations, because everything it must do has to work when the
application does not exist. It does keep the display's polarity waveform running during an
install, and the watchdog on every boot.

## Implementation

- OBCU and boot-state formats: [`obcu-update.md`](src:specs/obcu-update.md)
- Install protocol: [`flat-store-protocol.md`](src:specs/flat-store-protocol.md)
- Shared update logic: [`obc-dfu`](src:firmware/obc-dfu)
- Bootloader: [`obc-boot`](src:firmware/obc-boot)
- Package tool: [`obc-mkimage`](src:host/obc-mkimage)
- Web release client: [`release.ts`](src:builder/web/src/lib/firmware/release.ts)
- iOS release client: [`Firmware`](src:companion-ios/Packages/OBCKit/Sources/OBCTransport/Firmware)
