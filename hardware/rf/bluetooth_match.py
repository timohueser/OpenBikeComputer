"""Screen C48, R35 and C47 using a saved main_board.py Bluetooth field run."""

import argparse

import numpy as np

import common
from main_board import E12, part_impedance
from ti_ifa import BLUETOOTH, FREQS

# Trial 0402 values, in pF and nH. Q and effective permittivity are estimates.
CAPS = [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, *E12, 10.0]
COILS = [0.5, 0.7, *E12, 10.0, 12.0]
COIL_Q, CAP_Q, EPS_EFF = 40, 150, 3.2


def line(z, w, mm):
    """Lossless 50 ohm feed. A length error rotates the measured reflection at the next pad."""
    t = 1j * np.tan(w * mm * 1e-3 * np.sqrt(EPS_EFF) / common.C0)
    return common.Z0 * (z + common.Z0 * t) / (common.Z0 + z * t)


def sweep(result, feed_mm, test_mm):
    """Return S11 and radiated fraction on axes C48, R35, C47, frequency."""
    f = result["freq_hz"]
    if not np.array_equal(f, FREQS) or not np.isin(BLUETOOTH, result["radiated_hz"]).all():
        raise ValueError("expected a Bluetooth field run with in-band radiation samples")
    pick = np.isin(f, BLUETOOTH)
    s = result["s"][pick, 0, 0]
    radiated = result["radiated"][np.isin(result["radiated_hz"], BLUETOOTH), 0, 0].real
    share = radiated / (1 - abs(s)**2)
    w = 2 * np.pi * BLUETOOTH
    caps = part_impedance("C", np.array(CAPS)[:, None] * 1e-12, w, COIL_Q, CAP_Q)
    coils = part_impedance("L", np.array(COILS)[:, None] * 1e-9, w, COIL_Q, CAP_Q)
    shunt = np.vstack([0 * w, 1 / caps])
    series = np.vstack([0 * w, caps, coils])

    z = common.Z0 * (1 + s) / (1 - s)
    y = 1 / line(z, w, feed_mm)
    y1 = y + shunt[:, None, None, :]
    z2 = 1 / y1 + series[None, :, None, :]
    y2 = 1 / line(z2, w, test_mm)
    y3 = y2 + shunt[None, None, :, :]
    passed = (y.real / y1.real) * ((1 / y1).real / z2.real) * (y2.real / y3.real)
    reflection = (1 - common.Z0 * y3) / (1 + common.Z0 * y3)
    return reflection, share * passed * (1 - abs(reflection)**2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", help="Bluetooth JSON in the output directory")
    parser.add_argument("--feed-mm", type=float, required=True, help="AE2 to C48 and R35")
    parser.add_argument("--test-mm", type=float, required=True, help="R35 to C47 via J7")
    args = parser.parse_args()
    s, efficiency = sweep(common.load_json(args.run), args.feed_mm, args.test_mm)
    caps = [f"{c:g}pF" for c in CAPS]
    shunt = ["DNP", *caps]
    series = ["0R", *caps, *(f"{l:g}nH" for l in COILS)]
    # Rank by the weakest sample so a deep dip cannot hide a poor band edge.
    score = efficiency.min(axis=-1)
    fitted = np.count_nonzero(np.indices(score.shape), axis=0)
    for count in range(4):
        i = np.unravel_index(np.where(fitted == count, score, -np.inf).argmax(), score.shape)
        print(f"C48 {shunt[i[0]]}, R35 {series[i[1]]}, C47 {shunt[i[2]]}: "
              f"{100 * score[i]:.1f}% minimum, {100 * efficiency[i].mean():.1f}% mean, "
              f"worst S11 {common.db(s[i]).max():.1f} dB")


if __name__ == "__main__":
    main()
