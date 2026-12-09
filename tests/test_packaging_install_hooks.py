import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
INSTALL_FILE = REPO_ROOT / "packaging" / "arch" / "lume-shell.install"
BATTERY_INSTALLER = REPO_ROOT / "scripts" / "install-battery-charge-limit-system.sh"
BOOST_INSTALLER = REPO_ROOT / "scripts" / "install-cpu-boost-system.sh"


class TestPackagingAndInstallHooks(unittest.TestCase):
    def _write_fake_bin(self, bin_dir: Path, name: str, script_body: str) -> Path:
        path = bin_dir / name
        path.write_text("#!/usr/bin/env bash\nset -eu\n" + script_body + "\n", encoding="utf-8")
        path.chmod(path.stat().st_mode | stat.S_IXUSR)
        return path

    def test_post_install_keeps_power_units_disabled(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            calls_log = root / "systemctl.log"
            self._write_fake_bin(
                bin_dir,
                "systemctl",
                f'echo "$*" >> "{calls_log}"\nexit 0',
            )
            env = {
                **os.environ,
                "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}",
            }
            # Rewrite hardcoded system paths only inside a bash test subshell via sed -> safe isolation
            script = INSTALL_FILE.read_text(encoding="utf-8")
            script = script.replace("/etc/", str(root / "etc") + "/").replace(
                "/usr/local/libexec/", str(root / "libexec") + "/"
            ).replace(
                "/usr/lib/lumeshell/", str(root / "lib-lumeshell") + "/"
            )
            res = subprocess.run(
                ["bash", "-c", f"{script}\npost_install"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            calls = calls_log.read_text(encoding="utf-8")
            self.assertIn("disable --now quickshell-power-source-policy.service", calls)
            self.assertNotIn("enable", calls)
            self.assertIn("remain OFF by default", res.stdout)

    def test_post_upgrade_disables_unconfigured_policy_unit_or_restarts_configured_active(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            calls_log = root / "systemctl.log"
            self._write_fake_bin(
                bin_dir,
                "systemctl",
                f'''
echo "$*" >> "{calls_log}"
if [ "${{1:-}}" = "is-active" ]; then
  exit 0
fi
exit 0
''',
            )
            env = {**os.environ, "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}"}
            script = INSTALL_FILE.read_text(encoding="utf-8")
            script = script.replace("/etc/", str(root / "etc") + "/").replace(
                "/usr/local/libexec/", str(root / "libexec") + "/"
            ).replace(
                "/usr/lib/lumeshell/", str(root / "lib-lumeshell") + "/"
            )

            # Case 1: no /etc/lume-shell/power-policy.json -> disables legacy enabled service
            res1 = subprocess.run(
                ["bash", "-c", f"{script}\npost_upgrade"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res1.returncode, 0, res1.stderr)
            self.assertIn(
                "disable --now lumeshell-power-source-policy.service",
                calls_log.read_text(encoding="utf-8"),
            )

            # Case 2: existing opted-in /etc/lume-shell/power-policy.json + active -> try-restart
            calls_log.write_text("", encoding="utf-8")
            policy_dir = root / "etc" / "lume-shell"
            policy_dir.mkdir(parents=True, exist_ok=True)
            (policy_dir / "power-policy.json").write_text("{}\n", encoding="utf-8")
            res2 = subprocess.run(
                ["bash", "-c", f"{script}\npost_upgrade"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res2.returncode, 0, res2.stderr)
            calls2 = calls_log.read_text(encoding="utf-8")
            self.assertIn("try-restart lumeshell-power-source-policy.service", calls2)
            self.assertNotIn("disable --now lumeshell-power-source-policy.service", calls2)

    def test_manual_install_scripts_preserve_opt_in_defaults(self):
        bat_txt = BATTERY_INSTALLER.read_text(encoding="utf-8")
        boost_txt = BOOST_INSTALLER.read_text(encoding="utf-8")
        self.assertNotIn("systemctl enable lumeshell-power-source-policy.service", bat_txt)
        self.assertNotIn("initialize-default", boost_txt)
        self.assertNotIn("systemctl --user enable", boost_txt)


if __name__ == "__main__":
    unittest.main()
