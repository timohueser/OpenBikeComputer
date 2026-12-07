"""The Serbian OneGeology polygon layer and its five constituent abundances."""

import pyogrio


def geologic_units(archive, legend):
    inner = f"/vsizip/{{{archive}}}/SRB_OpenData_Geology_xml.zip"
    source = f"/vsizip/{{{inner}}}/SRB_OpenData_Geology.xml"
    rocks = [f"Litologija{i}" for i in range(1, 6)]
    abundance = [f"UcesceLitologije{i}_u_GeolJedinici" for i in range(1, 6)]
    meta, _, _, arrays = pyogrio.raw.read(source, layer="GeoloskaJedinica", read_geometry=False,
                                          columns=["OBJECTID", "KratakOpis", *rocks, *abundance],
                                          DOWNLOAD_SCHEMA="NO", WRITE_GFS="NO")
    fields = dict(zip(meta["fields"], arrays))
    codes = {}
    for i, unit in enumerate(fields["OBJECTID"]):
        # This legend description contradicts its single constituent, marked as limestone.
        if fields["KratakOpis"][i] == "Klastični sedimenti":
            continue
        all_rocks, principal = set(), set()
        for rock, share in zip(rocks, abundance):
            if name := fields[rock][i]:
                code = legend(name)
                all_rocks.add(code)
                if fields[share][i] in ("dominira", "pretežno", "glavni", "svi"):
                    principal.add(code)
        candidates = principal or all_rocks
        if len(candidates) == 1:
            codes[unit] = candidates.pop()
    return source, codes
