"""A provider's refusal ends a program of a prepare at once with its own exit code, so that `obc data` starts no more
blocks of the prepare and names the provider (specs/obc-data-prepared.md#prepare)."""

import contextlib
import re
import sys
import urllib.error

# `REFUSED` of host/obc-data-steps/src/prepared_tiles.rs.
REFUSED = 75
CODES = (403, 429)
# How GDAL names the HTTP status of a failed read of `/vsis3/` or `/vsicurl/`.
GDAL = re.compile(r"HTTP response code(?: on \S+)?: (\d{3})\b")
# The statuses that GDAL asks again (`GDAL_HTTP_RETRY_CODES`, GDAL 3.10 or newer); its default adds 429.
GDAL_RETRY_CODES = "500,502,503,504"


def refused(error):
    """Whether `error`, or an error that it came from, is a 403 or a 429 answer."""
    while error is not None:
        if isinstance(error, urllib.error.HTTPError):
            if error.code in CODES:
                return True
        elif (status := GDAL.search(str(error))) and int(status[1]) in CODES:
            return True
        error = error.__cause__ or error.__context__
    return False


@contextlib.contextmanager
def ends_refused():
    """End the program with REFUSED when the work inside raises a refusal."""
    try:
        yield
    except Exception as error:
        if not refused(error):
            raise
        print(f"refused: {error}", file=sys.stderr, flush=True)
        sys.exit(REFUSED)
