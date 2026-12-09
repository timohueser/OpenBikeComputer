"""Reference case 1: TI's small 2.4 GHz copper antenna on TI's own board.

The antenna is the meandered inverted F of TI's note AN043 (SWRA117D), the shape the main board
uses. The board is the CC2511 USB dongle of TI's reference design SWRC062: the copper comes from
its gerber files, the layer stack and the FR4 value from its readme. The published answer is
the measured reflection in figure 4 of the note.

Not in the model: the parts and tracks of the dongle, and the test cable TI soldered to the
feed. TI says the cable alone moves the dip by 5 to 10 MHz and its depth by 3 to 4 dB.
"""

import argparse

import numpy as np

import common

# Millimetres, in the x and y of TI's antenna drawing: x runs along the antenna edge of the
# board, y towards the antenna from just inside the ground edge. z runs from the bottom copper
# layer upwards.
ANTENNA = [  # layer 1, from IFA_USB.spl
    (0.50, -0.50, 1.40, 4.89),    # leg to ground
    (2.80, -0.50, 3.30, 4.89),    # leg to the feed
    (0.50, 4.39, 5.50, 4.89),
    (5.00, 1.75, 5.50, 4.89),
    (5.00, 1.75, 8.00, 2.25),
    (7.50, 1.75, 8.00, 4.89),
    (7.50, 4.39, 10.20, 4.89),
    (9.70, 1.75, 10.20, 4.89),
    (9.70, 1.75, 12.70, 2.25),
    (12.20, 1.75, 12.70, 4.89),
    (12.20, 4.39, 14.90, 4.89),
    (14.40, 0.45, 14.90, 4.89),
]
GROUND = (-0.17, -34.50, 14.73, 0.19)      # layer 2
BOARD = (-0.30, -35.03, 15.24, 5.25)       # the dongle with its strip of test pins cut off
PIN_STRIP = (-7.26, -35.03, -0.30, 5.25)   # bare FR4 that carries the two pin headers
USB_PLUG = (1.30, -50.80, 13.30, -31.40)   # metal shell, 4.5 mm high, on the ground end
Z_GROUND, Z_ANTENNA = 0.75, 1.00
FR4_EPS, FR4_LOSS = 4.5, 0.02
PORT = (2.80, -0.50, 3.30, 0.00)

F_LO, F_HI = 2.0e9, 3.0e9
FREQS = np.linspace(F_LO, F_HI, 201)
BLUETOOTH = FREQS[80:97:4]      # 2.40 to 2.48 GHz

# Read off figure 4 of the note: GHz, dB.
PUBLISHED = {
    "TI measured, test pins cut off": [
        (2.025, -2.3), (2.1, -3.4), (2.2, -4.8), (2.3, -6.0), (2.35, -7.2), (2.4, -9.4),
        (2.425, -11.0), (2.45, -13.4), (2.475, -17.1), (2.5, -18.5), (2.525, -15.4), (2.55, -11.7),
        (2.575, -9.2), (2.6, -7.6), (2.65, -5.6), (2.7, -4.6), (2.8, -3.2), (2.9, -2.3), (3.0, -1.6),
    ],
    "TI measured, whole dongle": [
        (2.0, -3.2), (2.1, -5.6), (2.15, -6.8), (2.2, -6.5), (2.25, -6.8), (2.3, -8.1),
        (2.35, -10.2), (2.4, -13.5), (2.425, -16.3), (2.45, -20.1), (2.475, -24.0), (2.5, -21.2),
        (2.525, -16.3), (2.55, -13.1), (2.6, -9.4), (2.65, -7.3), (2.7, -6.4), (2.8, -5.4),
        (2.9, -4.1), (3.0, -2.9),
    ],
}


def build(fine, with_pin_strip):
    fdtd, csx = common.new_model(F_LO, F_HI)
    board = (PIN_STRIP[0], *BOARD[1:]) if with_pin_strip else BOARD

    fr4 = common.lossy(csx, "fr4", FR4_EPS, FR4_LOSS, 2.45e9)
    fr4.AddBox([board[0], board[1], 0], [board[2], board[3], Z_ANTENNA], priority=1)

    copper = csx.AddMetal("antenna")
    for x0, y0, x1, y1 in ANTENNA:
        copper.AddBox([x0, y0, Z_ANTENNA], [x1, y1, Z_ANTENNA], priority=10)
    # Only layer 2 reaches the antenna: layer 3 is filled 11 mm further back, layer 4 not at all.
    ground = csx.AddMetal("ground")
    ground.AddBox([GROUND[0], GROUND[1], Z_GROUND], [GROUND[2], GROUND[3], Z_GROUND], priority=10)
    ground.AddBox([USB_PLUG[0], USB_PLUG[1], Z_GROUND], [USB_PLUG[2], USB_PLUG[3], Z_GROUND + 4.5],
                  priority=10)
    x0, y0, x1, y1 = ANTENNA[0]
    ground.AddBox([x0, y0, Z_GROUND], [x1, 0.0, Z_ANTENNA], priority=10)  # the via of the leg

    port = fdtd.AddLumpedPort(1, common.Z0, [PORT[0], PORT[1], Z_GROUND], [PORT[2], PORT[3], Z_ANTENNA],
                              "z", 1.0, priority=5)

    # The ground edge gets one line a third of a cell inside it; the line outside comes from
    # the antenna.
    common.mesh(
        fdtd, csx, F_LO, F_HI, copper, fine,
        fine_lines=([BOARD[0], BOARD[2]], [-1.0, GROUND[3] - fine / 3, BOARD[3]],
                    [0.5, Z_GROUND, Z_ANTENNA, 1.25, 1.5]),
        hull_lines=([board[0]], [USB_PLUG[1], USB_PLUG[3], BOARD[1], GROUND[1]],
                    [0.0, 0.25, Z_GROUND + 4.5]),
    )
    return fdtd, [port]


def measure(build_model, radiated_hz=BLUETOOTH):
    """Runs a model of this antenna. Returns the tuning curve with its dip, and the efficiency
    across the Bluetooth band: the share of the power sent to the antenna that it radiates. The
    rest comes back or turns into heat in the FR4. With more `radiated_hz` than the band, also
    the efficiency at the dip of the power that does not come back."""
    result = common.run(lambda active: build_model(), 1, FREQS, radiated_hz=radiated_hz)
    curve = common.db(result["s"][:, 0, 0])
    result["dip"] = common.dip(FREQS, curve)
    result["band_10db"] = common.band(FREQS, curve)
    radiated = np.real(result["radiated"][:, 0, 0])
    result["efficiency"] = radiated[np.isin(radiated_hz, BLUETOOTH)]
    line = (f"Bluetooth band: {curve[80:97].max():.1f} dB reflected at worst, "
            f"{100 * result['efficiency'].mean():.0f} % efficiency")
    if len(radiated_hz) > len(BLUETOOTH):
        taken = 1 - np.abs(result["s"][np.isin(FREQS, radiated_hz), 0, 0]) ** 2
        result["efficiency_at_dip"] = float(np.interp(result["dip"][0], radiated_hz, radiated / taken))
        line += f"; {100 * result['efficiency_at_dip']:.0f} % at the dip of what goes in"
    print(line)
    return result, curve


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--fine", type=float, default=0.2, help="largest cell across the antenna, mm")
    args.add_argument("--pin-strip", action="store_true", help="keep the FR4 strip of the test pins")
    args.add_argument("--out", default="ti_ifa")
    args = args.parse_args()

    result, curve = measure(lambda: build(args.fine, args.pin_strip))
    common.save_json(args.out + ".json", result)
    published = {k: (np.array(v)[:, 0] * 1e9, np.array(v)[:, 1]) for k, v in PUBLISHED.items()}
    common.plot(args.out + ".png", "TI 2.4 GHz copper antenna on TI's dongle board",
                {"our simulation": (FREQS, curve)}, published, marks=[(2.40e9, 2.48e9, "Bluetooth")])
    common.report(result)


if __name__ == "__main__":
    main()
