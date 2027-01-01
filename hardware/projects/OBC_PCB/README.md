# OBC main board

Open `OBC_PCB.kicad_pro` in KiCad 10. Keep the project library tables with the files.
Run electrical checks from this directory:

```sh
kicad-cli sch erc --format json -o /tmp/obc-erc.json OBC_PCB.kicad_sch
kicad-cli pcb drc --schematic-parity --format json -o /tmp/obc-drc.json OBC_PCB.kicad_pcb
```

## Before routing

ANT1 is a printed inverted-F. Its two pads are joined at DC. Keep the cleared strip free
on every layer, including the area over the USB socket. The shorting hole belongs to
the footprint. Keep both board fasteners within the reserved areas. The display cradle's feet
reach past the slots; their placement keepouts also protect the coax test access.

- Keep USB west of H3. Pass the GNSS feed east of H3 and west of the backlight slot
  on In5 between In4 and In6 ground. The GNSS width rules assume 0.15 mm to
  adjacent ground on In5 and 0.50 mm on the surface. Check both gaps after
  refill and [recalculate](https://jlcpcb.com/pcb-impedance-calculator/) if they change.
  Confirm both RF and USB impedances with the fabricator.
  Give each transition a close ground return. Keep J8 inline with R40 and C31.
- Give L7 and C32 local ground vias. The front fill below the slot needs a return to
  the reference plane. Follow [Nordic QEAA configuration 4](https://www.nordicsemi.com/Products/nPM1300/Development-resources)
  at U2 pin 4. Return C3/C18 to PVSS1 and C4/C17 to PVSS2 with a separate ground
  via at each PVSS pin. Reserve direct paths from pins 3 and 5 to L1 and L2.
- Remove R40 to measure at J8. Tune L1 and L5 together in the closed device with a
  fixed set of parts across USB, display, charging and mount variants. Compare receiver
  C/N₀ with the display, SD card, backlight and buzzer active and idle.
- Keep the BMP581 port clear and confirm the enclosure vents it. Verify compass
  readings with the final fasteners, mount, charge current and buzzer.

Use QGAA configuration 1 for U6. Nordic publishes the same QFN package for
[LM20A](https://www.nordicsemi.com/Products/nRF54LM20A/Reference-layout) and
[LM20B](https://www.nordicsemi.com/Products/nRF54LM20B/Reference-layout).
The files say LM20B. Fit LM20A. Join [DECRF and DECA](https://docs.nordicsemi.com/r/bundle/ps_nrf54lm20a/page/chapters/pin.html-qfn52)
directly, with C13 at pin 36 and C25 at pin 46. Keep C12 on DECD.
Keep the DCC end of L3 away from the 32 MHz crystal Y1: it switches.

The board is assembled by hand, so 0402 is the smallest size. The one exception is the
Bluetooth filter: L8–L10, C45, C46 and C56 are 0201, because Nordic's values belong to
those parts and their spacing. Another size there can raise the harmonic emissions.
Follow Nordic's layout from ANT through L10, with C45 returned to ground pin 35. C56
turns toward R39 to clear the shield frame. C13 stays clear of the XC1 and XC2 tracks.
Check the bend at C56 and the local returns on our eight-layer stack
against the four-layer reference. C56 stays on the radio side when R39 is
removed for measurements at J7. C47, R35 and C48 tune the printed AE2 antenna.

Check the exported mask and stencil before assembly. U6 uses Nordic copper
with 0.020 mm mask expansion for a 0.110 mm web at 0.4 mm pitch. U6 and U2 have
custom exposed-pad paste windows, U4 has a shared mask opening and J2 has local mask
overrides. A bulk footprint refresh can discard these changes.

## Decisions before fixing placement

- Obtain the MAX-F11N production land, mask and stencil drawings. U1's 18-pin
  mapping is checked but the footprint remains provisional. Confirm J6 tail pitch,
  exposed length, polarity, attachment method, LED current and forward voltage
  against the actual backlight. Check J1 contact orientation with the panel fitted.
- The [MAX-F10S](https://content.u-blox.com/sites/default/files/documents/MAX-F10S_DataSheet_UBXDOC-963802114-12732.pdf)
  is the L1/L5 fallback for U1. Package, pins and supply ranges agree; leave pins 16 and 17
  open (I²C). U1's copper matches figure 25 of its
  [integration manual](https://content.u-blox.com/sites/default/files/documents/MAX-F10S_IntegrationManual_UBXDOC-963802114-12892.pdf).
  Its paste pattern differs: a T-shape that reaches 0.6 mm past the copper, against 1:1 here.
  The receiver ignores GPS L5 until the firmware overrides its health status (section 2.1.4).
- The [MAX-M10S-00B](https://content.u-blox.com/sites/default/files/MAX-M10S_DataSheet_UBX-20035208.pdf)
  is an L1-only fallback for U1. UART, supply and RF pins agree. Leave pins 16 and 17
  open (I²C on the M10S, NC on the F11N). Verify the lands, supply ramps, backup
  operation and receiver configuration before fitting it.
- Keep J4 two-pin for the prototype (1 VBAT, 2 GND). Select a protected cell and
  verify harness polarity, charge voltage, current and temperature limits. Decide
  how to sense cell temperature before routing U2 pin 18. It is grounded, so keep
  charging disabled until cell protection and temperature limits are verified.
  Consider two pads for a separate insulated [103JT film NTC](https://www.semitec-global.com/products/thermistor_jt/)
  thermally coupled to the pouch without compressing it. Verify the resistance
  curve and program thresholds for the chosen cell. An underside PCB sensor
  faces an air gap and U5 reads its own temperature. Compare with a cell probe
  through cold starts, warm-up and charging. Test open and short faults and cutoffs.
- For a pack NTC, [JST ACH](https://www.jst-mfg.com/product/pdf/eng/eACH.pdf)
  BM03B needs a matching plug and different lands. The current orientation
  conflicts with H5 and the LCD flex. A candidate on B.Cu is J4 at (107.275, 115.15)
  mm, −90°, with TP2 at (105.45, 110.9) mm. Recheck the mated harness, clearance
  to ANT1, polarity and full DRC. For either NTC option, replace the direct ground
  tie with an optional 0 Ω link. Omit the link with a sensor. A fitted link needs
  [NTC monitoring disabled](https://docs.nordicsemi.com/r/bundle/ps_npm1300/page/chapters/charger.html-battery-temp-monitoring)
  and supplies no temperature protection.
- Confirm mounting hardware, cradle and shield clearances, button travel, vent
  and sealing, USB fold, cable reach and cell expansion allowance against the
  [Fusion fit checks](../../enclosure/export/README.md). Resolve the known screw
  and pouch interferences in Fusion before ordering.
- At 500 mA allow up to 100 mV across L101 at 25 °C and 25 mV across L102.
  [FL101](https://www.we-online.com/components/products/datasheet/744233900.pdf)
  uses the WE-CNSW HF land pattern. Route D+ through 1–2 and D− through 4–3.
  Check USB voltage under load, data transfers and GNSS C/N₀ with the cable attached.

## Power checks before routing and at bring-up

- Source [nPM1300 revision 2, QEAA-D00](https://docs.nordicsemi.com/r/bundle/comp_matrix_npm1300/page/comp/npm1300/npm1300_ic_revision_overview.html).
  Confirm the package marking. Revision 1 has a [BUCK transient](https://docs.nordicsemi.com/r/bundle/errata_npm1300_rev1/page/err/npm1300/rev1/latest/anomaly_300_30.html)
  during I²C activity. Check [revision 2 errata](https://docs.nordicsemi.com/r/bundle/errata_npm1300_rev2/page/err/npm1300/rev2/latest/err_300.html)
  27 and 28 when programming startup voltages and testing AUTO mode for noise.
- Budget each 200 mA buck separately. Confirm BUCK1 with the selected SD card
  at insertion, initialization and peak writes. Include the MCU, BLE, display
  logic and GNSS startup on BUCK2. Check effective capacitance with DC bias,
  tolerance and temperature on both bucks and U7. Establish the low-battery
  shutdown threshold under load before the display or SD supply falls out of range.
- Nordic's [maximum](https://docs.nordicsemi.com/r/bundle/nwp_050/page/wp/nwp_050/buck_output_capacitor.html)
  on a buck output is 20 µF effective, and all parts on +3V2 together come close to it.
  That is why C51 is 1 µF, although ST advises 10 µF at U4. Add no bulk capacitor to +3V2,
  and check its start-up and the dip on VSYS on the first board.
- [MAX-F11N](https://content.u-blox.com/sites/default/files/documents/MAX-F11-M11-series_DataSheet_UBXDOC-304424225-21561.pdf)
  VCC alone can draw 100 mA at startup. [U11](https://www.ti.com/lit/ds/symlink/tps22919.pdf)
  switches VCC and V_IO together. Put C20 at IN and join QOD to OUT at U11.
  Use [LS2](https://docs.nordicsemi.com/r/bundle/ps_npm1300/page/chapters/core_components/loadsw/doc/frontpage.html)
  in switch mode with active discharge to drive GNSS_EN. R81 holds ON low when LS2
  floats. Start GNSS after BUCK2 settles at 3.2 V. Stagger other loads to stay
  within the [200 mA shared budget](https://docs.nordicsemi.com/r/bundle/ps_npm1300/page/chapters/core_components/buck/doc/el_spec.html).
  Keep UART pins high impedance with pulls off before shutdown and until V_IO is valid.
  Check TP7 discharges before restarting. Backup lasts only while BUCK2 powers pin 6.
  Scope TP5, TP7, U1 pins 7 and 8 and input current on cold start and wake, with
  the display active and at the lowest operating battery voltage. Verify 25–3500 µs/V
  on V_IO and at least 25 µs/V on pin 6 at cold start.
- R2 starts BUCK2 at 2.2 V. A start voltage near the battery voltage can
  [lock the regulator](https://devzone.nordicsemi.com/f/nordic-q-a/129789/) at that voltage.
  The firmware must set 3.2 V before it enables the display, the SD supply or GNSS.
- Q1 discharges VDD2 whenever DISP_5V_EN is low, also after a PMIC reset. It stops near
  1.5 V, its gate threshold. Scope TP10 against VDD1 at a normal shutdown and at an abrupt reset.
- BUCK2 at 3.2 V ±5% spans 3.04–3.36 V. The panel requires 3.1–3.3 V at J1.
  This tolerance is accepted for the prototype. Check VDD1 during GNSS startup
  and VDD2 (4.85–5.15 V) during backlight changes. A retained
  COM_EN can leave static electrode drive after an MCU reset. Test reset with
  the panel powered and check TP14 and TP15.

## Placement and routing

Review a whole section at a time. Reserve the RF paths and their returns first, then
place and route power loops, clocks and fast buses before low-speed signals. In the
open KiCad editor, group edits by purpose for undo. Check the pin map, land patterns,
paste, polarity, fitted options and mechanical clearances against the part drawings.
Refill, save and compare DRC, parity and opens with the previous board. Inspect both
sides and the reference layers. Prefer clean 45° entries and parallel runs where
coupling permits. Check acute junctions, stubs, slots and return vias at transitions.

Protect GNSS in every section. Compare the same sources and loads before and after.

- Prioritize ride loads. Check U2 and U7 switching loops, U6 DC/DC, SD activity,
  display refresh, backlight and BLE transmit. Include shields and return paths.
  Check charging and cable currents separately from desktop USB data traffic.
  Keep tracks with more than 100 mA at least 8 mm from U4. The steel shield cans turn
  the field at U4, so the compass needs a soft-iron correction and not only an offset.
- Screen long parallel runs with the actual stack and copper gaps. For close calls,
  compare transfer to U1 pin 11 across L5 and L1 separately, then to the BLE feed.
  Use the routed layers, vias, real shield openings and fixed matching parts. The
  antenna model in [rf](../../rf/) replaces the inner layers with solid metal.
  Check the ranking on a finer grid and with plausible terminations.
- Compare supply disturbance at U1 pins 6–8 relative to local ground per ampere of
  load change. Keep this separate from RF coupling. Verify on hardware by alternating
  quiet and active loads and comparing the same satellites and signals at fixed orientation.

## Board GPIO map

This table describes the main PCB. The [firmware README](../../../firmware/obc-fw-nrf54l/README.md)
describes the development kit. Port the firmware pin assignments before running it on this board.
`LCD_*_MCU` is the net between U6 and its source resistor; `LCD_*` continues to J1.

| Device | Pad | GPIO | Signal | Connection |
| --- | --- | --- | --- | --- |
| U6 | 1 | P2.01 | SD_CLK | R9, 33 Ω at U6; fixed SD pin |
| U6 | 2 | P2.02 | SD_D0 | Fixed SD pin |
| U6 | 3 | P2.03 | SD_D2 | Fixed SD pin |
| U6 | 4 | P2.04 | SD_D1 | Fixed SD pin |
| U6 | 5 | P2.05 | SD_CMD | Fixed SD pin |
| U6 | 7 | P1.29 | COM_SOURCE |  |
| U6 | 8 | P1.30 | LCD_R0 | R69, 100 Ω at U6 |
| U6 | 9 | P1.31 | LCD_R1 | R70, 100 Ω at U6 |
| U6 | 10 | P1.00 | BUZZER_PWM |  |
| U6 | 11 | P1.01 | LCD_GSP | R77, 220 Ω at U6 |
| U6 | 12 | P1.02 | LCD_GEN | R78, 220 Ω at U6 |
| U6 | 13 | P1.03 | LCD_BSP | R80, 220 Ω at U6 |
| U6 | 14 | P1.04 | LCD_GCK | R76, 220 Ω at U6 |
| U6 | 15 | P1.05 | LCD_BCK | R75, 100 Ω at U6 |
| U6 | 16 | P1.06 | LCD_G0 | R71, 100 Ω at U6 |
| U6 | 22 | P1.07 | LCD_G1 | R72, 100 Ω at U6 |
| U6 | 23 | P1.08 | LCD_B0 | R73, 100 Ω at U6 |
| U6 | 24 | P1.09 | LCD_B1 | R74, 100 Ω at U6 |
| U6 | 25 | P0.03 | GPS_TXD | UARTE30 RX (module TX) |
| U6 | 26 | P0.04 | BTN_SELECT | GPIO SENSE wake |
| U6 | 27 | P0.06 | BTN_NEXT | GPIO SENSE wake |
| U6 | 28 | P0.07 | BTN_BACK | GPIO SENSE wake |
| U6 | 29 | P0.08 | PMIC_INT |  |
| U6 | 30 | P0.09 | GPS_RXD | UARTE30 TX (module RX) |
| U6 | 39 | P1.15 | BTN_PREV | GPIO SENSE wake |
| U6 | 40 | P1.16 | SDA | TWIM22 data |
| U6 | 41 | P1.18 | SCL | TWIM22 clock pin |
| U6 | 47 | P1.19 | ACC_INT1 | GPIO SENSE wake |
| U6 | 50 | P1.24 | LCD_INTB | R79, 220 Ω at U6 |
| U6 | 52 | P2.00 | SD_D3 | Fixed SD pin |
| U2 | 7 | GPIO0 | DISP_5V_EN |  |
| U2 | 8 | GPIO1 | PMIC_INT |  |
| U2 | 9 | GPIO2 | COM_EN |  |
| U2 | 10 | GPIO3 | LOUD |  |

Use standard drive for the LCD outputs. Disable NFC through `NFCT.PADCONFIG` before
using GSP and GEN. Keep both low during reset. Set SCL and SDA on the same port, with
high drive for the low level: the 2.2 kΩ pull-ups need 1.3 mA and standard drive guarantees 1 mA.
Hold SD_CLK low while the display uses the port; R82 covers a reset of U6.
Configure the crystal load capacitors and the internal DC/DC converter before use.
Program the bootloader through J5 before fitting the display.

For the LCD, measure 10–90% rise and fall times at J1. Target 25 ns or less;
the panel limit is 50 ns. The resistor values are initial values for board testing.
Check the image and GNSS reception while the display refreshes.

See Nordic's [port capabilities](https://docs.nordicsemi.com/r/bundle/ps_nrf54lm20a/page/gpio.html-concept_port_capabilities),
[clock-pin rules](https://docs.nordicsemi.com/r/bundle/ps_nrf54lm20a/page/chapters/pin.html-clock_pins)
and [GPIO electrical specification](https://docs.nordicsemi.com/r/bundle/ps_nrf54lm20a/page/elspec.html-unique_1225635930).
