from http.server import BaseHTTPRequestHandler, HTTPServer
import threading
import unittest
import urllib.error
import urllib.request

from tools import refusal


class Provider(BaseHTTPRequestHandler):
    """A stand-in provider that answers the status that the path names."""

    def do_GET(self):
        self.send_error(int(self.path.strip("/")))

    def log_message(self, *args):
        pass


class Refusal(unittest.TestCase):
    def test_a_403_or_429_ends_the_program_with_its_own_exit_code_and_another_error_stays(self):
        server = HTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        url = f"http://127.0.0.1:{server.server_port}"
        for code in (403, 429):
            with self.assertRaises(SystemExit) as ended, refusal.ends_refused():
                urllib.request.urlopen(f"{url}/{code}")
            self.assertEqual(ended.exception.code, refusal.REFUSED)
        with self.assertRaises(urllib.error.HTTPError), refusal.ends_refused():
            urllib.request.urlopen(f"{url}/503")
        # GDAL names the status of a read of /vsis3/ in its message.
        self.assertTrue(refusal.refused(RuntimeError("HTTP response code on https://eodata.example.org/a.tif: 429")))
        self.assertFalse(refusal.refused(RuntimeError("HTTP response code on https://example.org/403/a.tif: 500")))


if __name__ == "__main__":
    unittest.main()
