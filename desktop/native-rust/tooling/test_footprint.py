import contextlib
import io
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from footprint import run


class FootprintTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.binary = self.root / "app"
        self.binary.write_bytes(b"test")
        env = patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": ""})
        env.start()
        self.addCleanup(env.stop)

    def invoke(self, *args):
        with contextlib.redirect_stdout(io.StringIO()) as out, contextlib.redirect_stderr(io.StringIO()) as err:
            code = run(["--binary", str(self.binary), *args])
        return code, out.getvalue(), err.getvalue()

    def test_budget_boundary(self):
        self.assertEqual(self.invoke("--max-binary-bytes", "4")[0], 0)
        self.assertEqual(self.invoke("--max-binary-bytes", "3")[0], 1)

    def test_download_install_and_data_are_independent(self):
        installed = self.root / "installed"
        installed.mkdir()
        (installed / "payload").write_bytes(b"payload")
        data = self.root / "data"
        (data / "nested").mkdir(parents=True)
        (data / "nested" / "state").write_bytes(b"123")
        installer = self.root / "setup"
        installer.write_bytes(b"12")
        code, stdout, _ = self.invoke("--installer", str(installer), "--installed-dir", str(installed), "--app-data-dir", str(data))
        self.assertEqual(code, 0)
        self.assertEqual({name: row["bytes"] for name, row in json.loads(stdout).items()}, {
            "release_binary": 4,
            "installer_download": 2,
            "installed_application": 7,
            "local_app_data": 3,
        })

    def test_staged_payload_includes_exe_and_assets_not_the_installer(self):
        stage = self.root / "stage"
        stage.mkdir()
        (stage / "app.exe").write_bytes(b"test")
        (stage / "NOTICE").write_bytes(b"docs")
        code, stdout, _ = self.invoke("--staged-dir", str(stage))
        self.assertEqual(code, 0)
        scopes = json.loads(stdout)
        self.assertEqual(scopes["staged_application_payload"]["bytes"], 8)
        self.assertEqual(scopes["staged_application_payload"]["files"], 2)
        self.assertNotIn("installed_application", scopes)
        self.assertNotIn("installer_download", scopes)

    def test_missing_explicit_path_is_not_reported_as_zero(self):
        self.assertEqual(self.invoke("--installed-dir", str(self.root / "missing"))[0], 2)

    @unittest.skipIf(os.name == "nt", "requires symlink permission")
    def test_does_not_follow_links(self):
        data = self.root / "data"
        data.mkdir()
        (data / "link").symlink_to(self.root, target_is_directory=True)
        self.assertEqual(self.invoke("--app-data-dir", str(data))[0], 2)


if __name__ == "__main__":
    unittest.main()
