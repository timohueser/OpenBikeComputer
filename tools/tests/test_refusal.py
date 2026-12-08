from http.server import BaseHTTPRequestHandler, HTTPServer
import threading
import unittest
import urllib.error
import urllib.request

from tools import refusal


class Provider(BaseHTTPRequestHandler):
    """A stand-in provider that answers the status that the first part of the path names."""

    asked = []

    def answer(self):
        self.asked.append(self.path)
        self.send_error(int(self.path.strip("/").split("/")[0]))

    do_GET = do_HEAD = answer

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

    def test_gdal_does_not_ask_a_refusal_again_and_its_error_is_a_refusal(self):
        import rasterio

        server = HTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        settings = {"GDAL_HTTP_MAX_RETRY": 3, "GDAL_HTTP_RETRY_DELAY": 0.1, "GDAL_HTTP_RETRY_CODES": refusal.GDAL_RETRY_CODES}
        for code in (403, 429):
            Provider.asked.clear()
            with self.assertRaises(rasterio.errors.RasterioIOError) as raised, rasterio.Env(**settings):
                rasterio.open(f"/vsicurl/http://127.0.0.1:{server.server_port}/{code}/a.tif")
            self.assertTrue(refusal.refused(raised.exception), str(raised.exception))
            # GDAL asks for the head and then for the start of the file, each once.
            self.assertLessEqual(len(Provider.asked), 2, Provider.asked)


if __name__ == "__main__":
    unittest.main()
