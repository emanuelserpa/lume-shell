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

    def _sandboxed_install_script(self, root: Path) -> str:
        script = INSTALL_FILE.read_text(encoding="utf-8")
        return (
            script.replace('"/etc/', f'"{root}/etc/')
            .replace('"/usr/local/libexec/', f'"{root}/libexec/')
            .replace(" /etc/lume-shell", f" {root}/etc/lume-shell")
            .replace(" /usr/lib/lumeshell/", f" {root}/lib-lumeshell/")
        )

    def _run_hook(self, root: Path, bin_dir: Path, hook: str, home: Path | None = None):
        env = {
            **os.environ,
            "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}",
        }
        if home is not None:
            env["HOME"] = str(home)
        script = self._sandboxed_install_script(root)
        return subprocess.run(
            ["bash", "-c", f"{script}\n{hook}"],
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_post_install_fresh_is_idempotent_and_keeps_power_units_disabled(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            calls_log = root / "systemctl.log"
            self._write_fake_bin(
                bin_dir,
                "systemctl",
                f'echo "$*" >> "{calls_log}"\nexit 1',
            )
            self._write_fake_bin(bin_dir, "pacman", "exit 1")

            res1 = self._run_hook(root, bin_dir, "post_install")
            res2 = self._run_hook(root, bin_dir, "post_install")
            self.assertEqual(res1.returncode, 0, res1.stderr)
            self.assertEqual(res2.returncode, 0, res2.stderr)
            calls = calls_log.read_text(encoding="utf-8") if calls_log.exists() else ""
            self.assertNotIn("enable", calls)
            self.assertIn("remain OFF by default", res1.stdout)

    def test_known_legacy_files_are_removed_only_when_provenance_matches(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            calls_log = root / "systemctl.log"
            self._write_fake_bin(bin_dir, "systemctl", f'echo "$*" >> "{calls_log}"\nexit 0')
            self._write_fake_bin(bin_dir, "pacman", "exit 1")

            unit = root / "etc" / "systemd" / "system" / "quickshell-power-source-policy.service"
            bat_helper = root / "libexec" / "quickshell-battery-charge-limit"
            boost_helper = root / "libexec" / "quickshell-cpu-boost"
            bat_rule = root / "etc" / "polkit-1" / "rules.d" / "50-quickshell-battery-charge-limit.rules"
            boost_rule = root / "etc" / "polkit-1" / "rules.d" / "50-quickshell-cpu-boost.rules"
            for p in (unit, bat_helper, boost_helper, bat_rule, boost_rule):
                p.parent.mkdir(parents=True, exist_ok=True)

            unit.write_text(
                "[Unit]\nDescription=Quickshell power source policy\n[Service]\n"
                "ExecStart=/usr/local/libexec/quickshell-battery-charge-limit watch\n",
                encoding="utf-8",
            )
            bat_helper.write_text("#!/bin/sh\n# charge_control_end_threshold helper lumeshell\n", encoding="utf-8")
            boost_helper.write_text(
                "#!/bin/sh\n# Root-owned allowlisted writer for CPU frequency boost only.\n"
                "generic=/sys/devices/system/cpu/cpufreq/boost\n",
                encoding="utf-8",
            )
            bat_rule.write_text(
                'polkit.addRule(function(a,s){ return a.id=="org.freedesktop.policykit.exec" && a.lookup("program")=="/usr/local/libexec/quickshell-battery-charge-limit"; });\n',
                encoding="utf-8",
            )
            boost_rule.write_text(
                'polkit.addRule(function(a,s){ return a.id=="org.freedesktop.policykit.exec" && a.lookup("program")=="/usr/local/libexec/quickshell-cpu-boost"; });\n',
                encoding="utf-8",
            )

            res = self._run_hook(root, bin_dir, "post_install")
            self.assertEqual(res.returncode, 0, res.stderr)
            for p in (unit, bat_helper, boost_helper, bat_rule, boost_rule):
                self.assertFalse(p.exists(), f"Known legacy file {p} should have been removed")
            calls = calls_log.read_text(encoding="utf-8")
            self.assertIn("disable --now quickshell-power-source-policy.service", calls)
            self.assertIn("daemon-reload", calls)

    def test_unknown_modified_or_package_owned_files_are_preserved(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            calls_log = root / "systemctl.log"
            self._write_fake_bin(bin_dir, "systemctl", f'echo "$*" >> "{calls_log}"\nexit 0')

            unit = root / "etc" / "systemd" / "system" / "quickshell-power-source-policy.service"
            custom_boost = root / "libexec" / "quickshell-cpu-boost"
            owned_rule = root / "etc" / "polkit-1" / "rules.d" / "50-quickshell-cpu-boost.rules"
            unrelated_qs = root / "etc" / "systemd" / "system" / "quickshell-custom-bar.service"
            for p in (unit, custom_boost, owned_rule, unrelated_qs):
                p.parent.mkdir(parents=True, exist_ok=True)

            # Modified unit (custom ExecStart) + locally edited helper + unrelated quickshell unit
            unit.write_text("[Unit]\nDescription=My custom quickshell service\nExecStart=/usr/bin/my-custom\n", encoding="utf-8")
            custom_boost.write_text("#!/bin/sh\necho custom local script\n", encoding="utf-8")
            owned_rule.write_text('org.freedesktop.policykit.exec /usr/local/libexec/quickshell-cpu-boost\n', encoding="utf-8")
            unrelated_qs.write_text("[Unit]\nDescription=Unrelated DE service\n", encoding="utf-8")

            # Pretend owned_rule belongs to another pacman package
            self._write_fake_bin(
                bin_dir,
                "pacman",
                f'if [ "${{2:-}}" = "{owned_rule}" ]; then echo "{owned_rule} is owned by other-pkg 1.0"; exit 0; fi\nexit 1',
            )

            res = self._run_hook(root, bin_dir, "post_install")
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertTrue(unit.exists())
            self.assertTrue(custom_boost.exists())
            self.assertTrue(owned_rule.exists())
            self.assertTrue(unrelated_qs.exists())
            self.assertIn("preserving unrecognized or modified", res.stdout)
            calls = calls_log.read_text(encoding="utf-8") if calls_log.exists() else ""
            self.assertNotIn("disable --now quickshell-power-source-policy.service", calls)

    def test_post_upgrade_handles_global_boost_unit_preserves_user_prefs_and_uninstall_cleans_up(self):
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
if [ "${{1:-}}" = "--global" ] && [ "${{2:-}}" = "is-enabled" ]; then
  exit 0
fi
if [ "${{1:-}}" = "is-active" ]; then
  exit 0
fi
exit 0
''',
            )
            self._write_fake_bin(bin_dir, "pacman", "exit 1")

            user_home = root / "home" / "alice"
            user_pref = user_home / ".config" / "lume-shell" / "power" / "cpu-boost.json"
            user_pref.parent.mkdir(parents=True, exist_ok=True)
            user_pref.write_text('{"version": 1, "enabled": true}\n', encoding="utf-8")

            # Upgrade without /etc/lume-shell/power-policy.json disables old system unit & global boost unit
            res1 = self._run_hook(root, bin_dir, "post_upgrade", home=user_home)
            self.assertEqual(res1.returncode, 0, res1.stderr)
            calls1 = calls_log.read_text(encoding="utf-8")
            self.assertIn("--global disable lumeshell-cpu-boost-restore.service", calls1)
            self.assertIn("disable --now lumeshell-power-source-policy.service", calls1)
            self.assertIn("existing user preferences are preserved", res1.stdout)
            self.assertEqual(user_pref.read_text(encoding="utf-8"), '{"version": 1, "enabled": true}\n')

            # Opted-in policy triggers try-restart on upgrade
            calls_log.write_text("", encoding="utf-8")
            policy_dir = root / "etc" / "lume-shell"
            policy_dir.mkdir(parents=True, exist_ok=True)
            (policy_dir / "power-policy.json").write_text("{}\n", encoding="utf-8")
            res2 = self._run_hook(root, bin_dir, "post_upgrade", home=user_home)
            self.assertEqual(res2.returncode, 0, res2.stderr)
            calls2 = calls_log.read_text(encoding="utf-8")
            self.assertIn("try-restart lumeshell-power-source-policy.service", calls2)

            # Uninstall calls reset-policy, disables units, removes empty /etc/lume-shell, and is idempotent
            lib_dir = root / "lib-lumeshell"
            lib_dir.mkdir(parents=True, exist_ok=True)
            fake_helper = self._write_fake_bin(
                lib_dir,
                "lumeshell-battery-charge-limit",
                f'if [ "${{1:-}}" = "reset-policy" ]; then rm -f "{policy_dir / "power-policy.json"}"; fi\nexit 0',
            )
            fake_helper.chmod(0o755)
            res3 = self._run_hook(root, bin_dir, "pre_remove", home=user_home)
            res4 = self._run_hook(root, bin_dir, "pre_remove", home=user_home)
            self.assertEqual(res3.returncode, 0, res3.stderr)
            self.assertEqual(res4.returncode, 0, res4.stderr)
            self.assertFalse(policy_dir.exists())
            self.assertTrue(user_pref.exists())

    def test_manual_install_scripts_preserve_opt_in_defaults(self):
        bat_txt = BATTERY_INSTALLER.read_text(encoding="utf-8")
        boost_txt = BOOST_INSTALLER.read_text(encoding="utf-8")
        self.assertNotIn("systemctl enable lumeshell-power-source-policy.service", bat_txt)
        self.assertNotIn("initialize-default", boost_txt)
        self.assertNotIn("systemctl --user enable", boost_txt)


if __name__ == "__main__":
    unittest.main()
