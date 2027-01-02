#!/usr/bin/env python3
import importlib.util
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True

SCRIPT_PATH = Path(__file__).resolve().parents[1] / "scripts" / "theme-manager.py"
SPEC = importlib.util.spec_from_file_location("theme_manager", SCRIPT_PATH)
tm = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(tm)
from theme_system import qt_environment as qt_environment

CATALOG_PATH = Path(__file__).resolve().parents[1] / "scripts" / "theme_catalog.py"
CATALOG_SPEC = importlib.util.spec_from_file_location("theme_catalog_mod", CATALOG_PATH)
tc = importlib.util.module_from_spec(CATALOG_SPEC)
CATALOG_SPEC.loader.exec_module(tc)


def relative_luminance(hex_color):
    rgb = tm.hex_to_rgb_tuple(hex_color)
    linear = [channel / 12.92 if channel <= 0.04045 else ((channel + 0.055) / 1.055) ** 2.4
              for channel in (component / 255 for component in rgb)]
    return sum(channel * weight for channel, weight in zip(linear, (0.2126, 0.7152, 0.0722)))


def contrast_ratio(foreground, background):
    lighter = max(relative_luminance(foreground), relative_luminance(background))
    darker = min(relative_luminance(foreground), relative_luminance(background))
    return (lighter + 0.05) / (darker + 0.05)


class TestThemeManager(unittest.TestCase):
    def test_qt_environment_detection_isolated_from_cli_orchestration(self):
        config_home = Path(self._tmpdir.name) / "config"
        qt6_config = config_home / "qt6ct" / "qt6ct.conf"
        qt6_config.parent.mkdir(parents=True)
        qt6_config.write_text("[Appearance]\nstyle=kvantum\n", encoding="utf-8")
        qt6_plugins = Path(self._tmpdir.name) / "qt6-plugins"

        with patch.dict(os.environ, {"QT_QPA_PLATFORMTHEME": "qt6ct"}), \
             patch.object(qt_environment, "_qt_plugin_dirs", return_value=([qt6_plugins], [])), \
             patch.object(qt_environment, "_read_systemd_user_qt_env", return_value={}):
            result = tm.detect_qt_environment(config_home=config_home)

        self.assertIn("qt6ct", result["backends"])
        self.assertNotIn("kvantum", result["backends"])
        self.assertEqual(result["qt6_style"], "kvantum")
        self.assertIn("qt6ct-platformtheme", result["missing_plugins"])

    def test_cli_holds_lock_during_adapter_application(self):
        import fcntl
        import io

        def apply_theme(theme_id):
            with (tm.STATE_DIR / "theme-manager.lock").open("a") as contender:
                with self.assertRaises(BlockingIOError):
                    fcntl.flock(contender, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return {"ok": True}

        with patch.object(sys, "argv", [str(SCRIPT_PATH), "set", "nord"]), \
                patch.object(tm, "cmd_set", side_effect=apply_theme), \
                patch("sys.stdout", new_callable=io.StringIO):
            self.assertEqual(tm.main(), 0)
        with (tm.STATE_DIR / "theme-manager.lock").open("a") as contender:
            fcntl.flock(contender, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def setUp(self):
        # Isola os testes do estado real do usuário (~/.local/state,
        # ~/.cache, ~/.config/ghostty e ~/.config/kitty): escritas em tmp.
        import tempfile
        from unittest.mock import patch
        self._tmpdir = tempfile.TemporaryDirectory()
        t = Path(self._tmpdir.name)
        self._path_overrides = {
            "STATE_DIR": t / "state",
            "STATE_FILE": t / "state" / "theme.json",
            "CHAMELEON_PALETTE_FILE": t / "state" / "chameleon-palette.json",
            "CANONICAL_PALETTE_FILE": t / "state" / "current_palette.json",
            "ADAPTERS_FILE": t / "state" / "adapters.json",
            "ADAPTER_PREFS_FILE": t / "state" / "adapter-preferences.json",
            "DEFAULT_WALLPAPER_PATH": t / "current_wallpaper",
            "HYPR_CACHE_DIR": t / "hypr",
            "HYPR_THEME_LUA": t / "hypr" / "theme.lua",
            "HYPRLOCK_COLORS_CONF": t / "hypr" / "hyprlock_colors.conf",
            "GHOSTTY_CONFIG_PATH": t / "ghostty" / "config",
            "GHOSTTY_THEMES_DIR": t / "ghostty" / "themes",
            "KITTY_CONFIG_PATH": t / "home" / ".config" / "kitty" / "kitty.conf",
            "KITTY_THEME_FILE": t / "state" / "kitty-theme.conf",
            "KITTY_RUNTIME_DIR": t / "run",
            "FASTFETCH_CONFIG_PATH": t / "home" / ".config" / "fastfetch" / "config.jsonc",
            "MANGO_CONFIG_PATH": t / "home" / ".config" / "mango" / "config.conf",
            "OMARCHY_COLORS_PATH": t / "state" / "omarchy" / "current" / "theme" / "colors.toml",
            "FLUXER_THEME_FILE": t / "state" / "fluxer-theme.css",
            "REGREET_SHARE_DIR": t / "var" / "lib" / "lume-greeter",
        }
        self._orig_paths = {}
        for key, val in self._path_overrides.items():
            self._orig_paths[key] = getattr(tm, key)
            setattr(tm, key, val)
        tm.MANGO_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.MANGO_CONFIG_PATH.write_text(
            "\n".join(f"{key}=0x00000000" for key in (
                "group_bar_decorate_fg_color", "group_bar_decorate_bg_color",
                "group_bar_decorate_focus_fg_color", "group_bar_decorate_focus_bg_color",
                "group_bar_decorate_border_color")) + "\n",
            encoding="utf-8",
        )
        tm.KITTY_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.KITTY_CONFIG_PATH.write_text("font_size 11\n", encoding="utf-8")
        # Neutraliza contato com a sessão viva: Ghostty e Kitty nunca
        # recebem sinais ou comandos durante os testes.
        # A lógica de broadcast em si continua exercitada (entrega p/ zero
        # ptys), só sem destinatários.
        self._proc_patchers = [
            patch.object(tm, "get_ghostty_ptys", return_value=[]),
            patch.object(tm, "reload_ghostty", return_value=True),
            patch.object(tm, "reconfigure_labwc", return_value=True),
            patch.object(tm, "is_mango_session", return_value=False),
        ]
        for p in self._proc_patchers:
            p.start()
        # Verificação de adapters lê XDG_*/home em tempo de chamada:
        # aponta tudo para tmp.
        self._env_patch = patch.dict("os.environ", {
            "XDG_CONFIG_HOME": str(t / "home" / ".config"),
            "XDG_CACHE_HOME": str(t / "home" / ".cache"),
            "XDG_DATA_HOME": str(t / "home" / ".local" / "share"),
            "LUMESHELL_NO_LIVE_ENV": "1",
        })
        self._env_patch.start()
        self._home_patch = patch.object(Path, "home", return_value=t / "home")
        self._home_patch.start()

    def tearDown(self):
        for p in self._proc_patchers:
            p.stop()
        self._env_patch.stop()
        self._home_patch.stop()
        for key, val in self._orig_paths.items():
            setattr(tm, key, val)
        self._tmpdir.cleanup()

    def test_no_side_effects_on_real_user_state(self):
        from PIL import Image

        real_state = Path.home() / ".local" / "state" / "lume-shell"
        watched = [
            real_state / "theme.json",
            real_state / "chameleon-palette.json",
            real_state / "current_palette.json",
            Path.home() / ".cache" / "current_wallpaper",
        ]
        before = {str(p): (p.read_bytes() if p.is_file() else None) for p in watched}

        img = Path(self._tmpdir.name) / "wallpaper.png"
        Image.new("RGB", (64, 64), color=(30, 80, 180)).save(img)
        tm.extract_chameleon_palette(img)
        tm.cmd_update_wallpaper()
        tm.export_canonical_palette(tm.THEMES["catppuccin-mocha"])

        for p in watched:
            current = p.read_bytes() if p.is_file() else None
            self.assertEqual(current, before[str(p)], f"test run modified real user file {p}")

    def test_no_live_process_contact(self):
        # Descoberta de ptys e reload do Ghostty estão neutralizados:
        # nenhum teste pode repintar ou recarregar terminais reais.
        self.assertEqual(tm.get_ghostty_ptys(), [])
        self.assertTrue(tm.reload_ghostty())

    def test_adapter_state_verified_not_assumed(self):
        sample = tm.THEMES["catppuccin-mocha"]
        # Sem registro: get relata fora de sync mesmo com arquivos presentes.
        res = tm.cmd_get("catppuccin-mocha")
        self.assertTrue(res["ok"])
        self.assertFalse(res["adapters"]["hyprland"])
        self.assertFalse(res["adapters"]["hyprlock"])
        self.assertFalse(res["adapters"]["fastfetch"])
        # Após aplicar de verdade: get relata em sync.
        import subprocess as _sp
        from unittest.mock import patch as _patch
        _fake_ok = _sp.CompletedProcess(args=[], returncode=0, stdout="", stderr="")
        with _patch.object(tm.subprocess, "run", return_value=_fake_ok):
            adapters = tm.apply_all_adapters(
                "catppuccin-mocha", sample,
                ghostty_config=Path(self._tmpdir.name) / "ghostty_config",
                ghostty_themes_dir=Path(self._tmpdir.name) / "ghostty_themes",
                hypr_cache_dir=Path(self._tmpdir.name) / "hypr",
                gtk_config_home=Path(self._tmpdir.name) / "home" / ".config",
                gtk_themes_dir=Path(self._tmpdir.name) / "home" / ".themes",
                btop_config_home=Path(self._tmpdir.name) / "home" / ".config",
                enabled_adapters={aid: True for aid in tm.EXTERNAL_ADAPTER_IDS},
            )
        # ghostty config inexistente -> False; hypr/hyprlock gravam tmp -> True
        self.assertFalse(adapters["ghostty"])
        self.assertTrue(adapters["hyprland"])
        self.assertTrue(adapters["hyprlock"])
        self.assertTrue(adapters["gtk"])
        self.assertTrue(adapters["labwc"])
        self.assertFalse(adapters["fastfetch"])
        res = tm.cmd_get("catppuccin-mocha")
        self.assertFalse(res["adapters"]["ghostty"])
        self.assertTrue(res["adapters"]["hyprland"])
        self.assertTrue(res["adapters"]["hyprlock"])
        self.assertTrue(res["adapters"]["gtk"])
        self.assertTrue(res["adapters"]["labwc"])
        self.assertFalse(res["adapters"]["fastfetch"])
        # Paleta diferente invalida o registro.
        other = dict(sample)
        other["colors"] = dict(sample["colors"], accent="#000000")
        self.assertFalse(tm.adapter_in_sync("hyprland", "catppuccin-mocha", other))

    def test_regreet_assets_follow_wallpaper_and_active_palette(self):
        from PIL import Image

        first = Path(self._tmpdir.name) / "wallpaper-one.png"
        second = Path(self._tmpdir.name) / "wallpaper-two.png"
        Image.new("RGB", (64, 32), color=(30, 80, 180)).save(first)
        Image.new("RGB", (96, 48), color=(180, 80, 30)).save(second)
        tm.REGREET_SHARE_DIR.mkdir(parents=True)
        palette = tm.THEMES["catppuccin-mocha"]

        self.assertTrue(tm.sync_regreet_theme(
            "catppuccin-mocha", palette, first))
        image_path = tm.REGREET_SHARE_DIR / "background.jpg"
        css_path = tm.REGREET_SHARE_DIR / "regreet.css"
        first_meta = (tm.REGREET_SHARE_DIR / "background-source.json").read_text()
        self.assertTrue(image_path.is_file())
        self.assertIn(palette["colors"]["accent"], css_path.read_text().lower())
        self.assertTrue(tm.verify_adapter("regreet", "catppuccin-mocha", palette))

        self.assertTrue(tm.sync_regreet_theme(
            "catppuccin-mocha", palette, second))
        second_meta = (tm.REGREET_SHARE_DIR / "background-source.json").read_text()
        self.assertNotEqual(first_meta, second_meta)
        self.assertIn(str(second.resolve()), second_meta)

    def test_themes_catalog_contains_popular_themes(self):
        self.assertIn("catppuccin-mocha", tm.THEMES)
        self.assertIn("tokyo-night", tm.THEMES)
        self.assertIn("nord", tm.THEMES)
        self.assertIn("gruvbox", tm.THEMES)
        self.assertIn("dracula", tm.THEMES)
        self.assertIn("rose-pine", tm.THEMES)
        self.assertIn("catppuccin-latte", tm.THEMES)
        self.assertIn("ghostty", tm.THEMES)
        self.assertIn("chameleon", tm.THEMES)
        self.assertIn("chameleon-oled", tm.THEMES)
        self.assertIn("chameleon-light", tm.THEMES)
        self.assertEqual(
            {theme for theme in tm.THEMES if theme.startswith("chameleon")},
            {"chameleon", "chameleon-light", "chameleon-oled"},
        )

    def test_theme_tokens_contract(self):
        required_keys = {
            "backgroundAlpha", "backgroundOpaque", "surface", "surfaceHover",
            "foreground", "offWhite", "grey", "red", "green", "yellow",
            "blue", "pink", "cyan", "orange", "accent"
        }
        for tid, data in tm.THEMES.items():
            self.assertIn("colors", data)
            colors = data["colors"]
            for key in required_keys:
                self.assertIn(key, colors, f"Theme '{tid}' missing key '{key}'")

    def test_cmd_list_contract(self):
        res = tm.cmd_list()
        self.assertTrue(res["ok"])
        self.assertIsNone(res["error"])
        self.assertIsInstance(res["themes"], list)
        self.assertGreaterEqual(len(res["themes"]), 8)
        names = [t["name"].lower() for t in res["themes"]]
        self.assertEqual(names, sorted(names))

    def test_cmd_get_valid_and_invalid(self):
        res_mocha = tm.cmd_get("catppuccin-mocha")
        self.assertTrue(res_mocha["ok"])
        self.assertEqual(res_mocha["theme"]["name"], "Catppuccin Mocha")

        res_invalid = tm.cmd_get("nonexistent_theme_xyz")
        self.assertFalse(res_invalid["ok"])
        self.assertIn("não encontrado", res_invalid["error"])

    def test_cmd_set_and_next(self):
        tm.save_adapter_preferences({"ghostty": True})
        with patch.object(tm, "write_current_theme_id", return_value="nord"), \
             patch.object(tm, "read_current_theme_id", return_value="catppuccin-mocha"), \
             patch.object(tm, "sync_ghostty_theme", return_value=True):
            res = tm.cmd_set("nord")
            self.assertTrue(res["ok"])
            self.assertEqual(res["current"], "nord")
            self.assertTrue(res.get("ghostty_synced"))

            res_next = tm.cmd_next()
            self.assertTrue(res_next["ok"])

    def test_sync_ghostty_theme(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmpdir:
            cfg = Path(tmpdir) / "config"
            cfg.write_text("font-size = 12\ntheme = Catppuccin Mocha\nwindow-padding = 10\n", encoding="utf-8")

            # Update to tokyo-night
            ok = tm.sync_ghostty_theme("tokyo-night", config_path=cfg)
            self.assertTrue(ok)
            content = cfg.read_text(encoding="utf-8")
            self.assertIn("theme = TokyoNight", content)
            self.assertNotIn("Catppuccin Mocha", content)

            # Update to ghostty
            ok = tm.sync_ghostty_theme("ghostty", config_path=cfg)
            self.assertTrue(ok)
            content = cfg.read_text(encoding="utf-8")
            self.assertIn("theme = Ghostty Default Style Dark", content)

            # Nonexistent file
            no_file = Path(tmpdir) / "does_not_exist"
            self.assertFalse(tm.sync_ghostty_theme("nord", config_path=no_file))

            # Unknown theme id
            self.assertFalse(tm.sync_ghostty_theme("unknown-xyz", config_path=cfg))

    def test_sync_labwc_theme(self):
        sample = tm.THEMES["catppuccin-mocha"]
        # verify_adapter resolve via XDG_CONFIG_HOME (isolado no setUp):
        # escreve no mesmo lugar que a verificação lê.
        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        ok = tm.sync_labwc_theme(palette=sample, config_home=cfg_home)
        self.assertTrue(ok)
        target = cfg_home / "labwc" / "themerc-override"
        content = target.read_text(encoding="utf-8")
        self.assertIn("window.active.border.color: #89b4fa", content)
        self.assertIn("menu.items.bg.color: #1e1e2e", content)
        # Registro + verificação releem o destino (nunca só existência).
        self.assertTrue(tm.adapter_in_sync("labwc", "catppuccin-mocha", sample))
        other = dict(sample)
        other["colors"] = dict(sample["colors"], accent="#000000")
        self.assertFalse(tm.adapter_in_sync("labwc", "catppuccin-mocha", other))
        # Sem paleta não escreve nem registra ok.
        self.assertFalse(tm.sync_labwc_theme(palette=None, config_home=cfg_home))

    def test_sync_sway_theme(self):
        sample = tm.THEMES["catppuccin-mocha"]
        cache_dir = Path(os.environ["XDG_CACHE_HOME"]) / "sway"
        with patch.object(tm, "is_sway_session", return_value=True), \
             patch.object(tm, "reload_sway", return_value=True) as mock_reload:
            ok = tm.sync_sway_theme(palette=sample, cache_dir=cache_dir)
        self.assertTrue(ok)
        mock_reload.assert_called_once()
        target = cache_dir / "theme.conf"
        content = target.read_text(encoding="utf-8")
        self.assertIn("client.focused", content)
        self.assertIn("#89b4fa", content)
        self.assertIn("client.unfocused", content)
        self.assertIn("client.urgent", content)
        self.assertTrue(tm.adapter_in_sync("sway", "catppuccin-mocha", sample))
        self.assertFalse(tm.sync_sway_theme(palette=None, cache_dir=cache_dir))

    def test_labwc_write_failure_preserves_previous_file_and_retry_recovers(self):
        sample = tm.THEMES["catppuccin-mocha"]
        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        target = cfg_home / "labwc" / "themerc-override"
        target.parent.mkdir(parents=True, exist_ok=True)
        prev_lume_cfg = "# Generated by Lume Shell Theme Manager\n# previous-valid-config\n"
        target.write_text(prev_lume_cfg, encoding="utf-8")
        original_replace = Path.replace

        def fail_theme_replace(path, destination):
            if destination == target:
                raise OSError("simulated interrupted write")
            return original_replace(path, destination)

        with patch.object(Path, "replace", new=fail_theme_replace):
            self.assertFalse(tm.sync_labwc_theme(sample, config_home=cfg_home))

        self.assertEqual(target.read_text(encoding="utf-8"), prev_lume_cfg)
        self.assertFalse(tm.adapter_in_sync("labwc", "catppuccin-mocha", sample))
        self.assertTrue(tm.sync_labwc_theme(sample, config_home=cfg_home))
        self.assertTrue(tm.adapter_in_sync("labwc", "catppuccin-mocha", sample))

    def test_gtk_invalid_settings_are_reported_out_of_sync_until_repaired(self):
        sample = tm.THEMES["catppuccin-mocha"]
        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        gtk3_settings = cfg_home / "gtk-3.0" / "settings.ini"
        gtk3_settings.parent.mkdir(parents=True, exist_ok=True)
        gtk3_settings.write_text("[Settings\ninvalid", encoding="utf-8")
        themes_dir = Path(self._tmpdir.name) / "home" / ".themes"

        with patch.object(tm.shutil, "which", return_value=None):
            # Must not mask corrupted GTK3 INI as full GTK success via `or` aggregation.
            self.assertFalse(tm.sync_gtk_theme(
                "catppuccin-mocha", sample,
                config_home=cfg_home, themes_dir=themes_dir))
        details = tm.adapter_details_snapshot("catppuccin-mocha", sample)
        self.assertEqual(details["gtk"]["status"], "partial")
        self.assertEqual(details["gtk3"]["status"], "failed")
        self.assertIn(details["gtk4"]["status"], ("partial", "configured"))
        self.assertFalse(tm.adapter_in_sync("gtk", "catppuccin-mocha", sample))

        gtk3_settings.write_text("[Settings]\n", encoding="utf-8")
        with patch.object(tm.shutil, "which", return_value=None):
            self.assertTrue(tm.sync_gtk_theme(
                "catppuccin-mocha", sample,
                config_home=cfg_home, themes_dir=themes_dir))
        self.assertTrue(tm.adapter_in_sync("gtk", "catppuccin-mocha", sample))

    def test_sync_mango_theme(self):
        sample = tm.THEMES["catppuccin-mocha"]
        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        config = cfg_home / "mango" / "config.conf"
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text(
            "group_bar_decorate_fg_color=0x00000000\n"
            "group_bar_decorate_bg_color=0x00000000\n"
            "group_bar_decorate_focus_fg_color=0x00000000\n"
            "group_bar_decorate_focus_bg_color=0x00000000\n"
            "group_bar_decorate_border_color=0x00000000\n",
            encoding="utf-8",
        )
        self.assertTrue(tm.sync_mango_theme(sample))
        content = config.read_text(encoding="utf-8")
        accent = sample["colors"]["accent"]
        self.assertIn(f"group_bar_decorate_focus_bg_color={tm.to_theme_hex_rgba(accent, 0xEE)}", content)
        self.assertIn(f"group_bar_decorate_border_color={tm.to_theme_hex_rgba(accent, 0xEE)}", content)
        self.assertTrue(tm.adapter_in_sync("mango", "catppuccin-mocha", sample))
        self.assertFalse(tm.sync_mango_theme(None))

    def test_chameleon_palette_extraction(self):
        import tempfile
        from PIL import Image

        with tempfile.TemporaryDirectory() as tmpdir:
            img_path = Path(tmpdir) / "test_wallpaper.png"
            img = Image.new("RGB", (64, 64), color=(30, 80, 180))
            img.save(img_path)

            palette = tm.extract_chameleon_palette(img_path)
            self.assertEqual(palette["id"], "chameleon")
            self.assertEqual(palette["name"], "Chameleon")
            self.assertIn("colors", palette)
            self.assertTrue(palette["colors"]["backgroundOpaque"].startswith("#"))
            self.assertTrue(palette["colors"]["accent"].startswith("#"))

    def test_chameleon_fallback_when_missing(self):
        palette = tm.extract_chameleon_palette("/path/to/nonexistent/wallpaper_12345.png")
        self.assertEqual(palette["id"], "chameleon")
        self.assertIn("colors", palette)

    def test_sync_ghostty_theme_chameleon(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmpdir:
            cfg = Path(tmpdir) / "config"
            cfg.write_text("font-size = 12\ntheme = Catppuccin Mocha\n", encoding="utf-8")
            themes_dir = Path(tmpdir) / "themes"

            ok = tm.sync_ghostty_theme("chameleon", config_path=cfg, themes_dir=themes_dir)
            self.assertTrue(ok)
            content = cfg.read_text(encoding="utf-8")
            self.assertIn("theme = chameleon", content)
            self.assertNotIn("Catppuccin Mocha", content)
            self.assertTrue((themes_dir / "chameleon").is_file())
            theme_content = (themes_dir / "chameleon").read_text(encoding="utf-8")
            self.assertIn("palette = 0=", theme_content)
            self.assertIn("palette = 15=", theme_content)
            self.assertIn("background = ", theme_content)
            self.assertIn("foreground = ", theme_content)
            self.assertIn("cursor-color = ", theme_content)

    def test_generate_ghostty_chameleon_theme(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmpdir:
            themes_dir = Path(tmpdir) / "themes"
            sample_palette = tm.get_chameleon_fallback()
            path = tm.generate_ghostty_chameleon_theme(palette=sample_palette, themes_dir=themes_dir)
            self.assertTrue(path.is_file())
            content = path.read_text(encoding="utf-8")
            self.assertIn(f"background = {sample_palette['colors']['backgroundOpaque']}", content)
            self.assertIn(f"cursor-color = {sample_palette['colors']['accent']}", content)

    def test_cmd_update_wallpaper(self):
        with patch.object(tm, "read_current_theme_id", return_value="catppuccin-mocha"):
            res = tm.cmd_update_wallpaper()
            self.assertTrue(res["ok"])
            self.assertEqual(res["theme"]["id"], "chameleon")
            self.assertFalse(res["ghostty_synced"])
            # Ramo estático: relata todos os adapters com estado verificado.
            self.assertEqual(
                set(res["adapters"]),
                {"lume-shell", "kitty", "ghostty", "hyprland", "hyprlock",
                "gtk", "btop", "mousepad", "qt", "labwc", "mango", "fastfetch",
                "omarchy", "fluxer", "regreet"})

        tm.save_adapter_preferences({"ghostty": True})
        with patch.object(tm, "read_current_theme_id", return_value="chameleon"), \
             patch.object(tm, "write_current_theme_id", return_value="chameleon"), \
             patch.object(tm, "detect_current_wallpaper", return_value="/nonexistent.png"), \
             patch.object(tm, "sync_ghostty_theme", return_value=True):
            res = tm.cmd_update_wallpaper()
            self.assertTrue(res["ok"])
            self.assertTrue(res["ghostty_synced"])

    def test_oklch_science(self):
        L, C, h = tm.rgb_to_oklch(255, 0, 0)
        self.assertGreater(L, 0.5)
        self.assertGreater(C, 0.2)
        hex_col = tm.oklch_to_rgb(L, C, h)
        self.assertEqual(hex_col.lower(), "#ff0000")

    def test_harmonized_semantics(self):
        dom_h = 236.0  # Blue hue
        sem = tm.generate_harmonized_semantics(dom_h)
        sem_light = tm.generate_harmonized_semantics(dom_h, is_light=True)
        for name in ["red", "orange", "yellow", "green", "cyan", "blue", "pink"]:
            self.assertIn(name, sem)
            self.assertTrue(sem[name].startswith("#"))
            self.assertIn(name, sem_light)
            self.assertTrue(sem_light[name].startswith("#"))
        # Light semantics must remain darker/higher-contrast than dark semantics.
        for name in ["red", "orange", "yellow", "green", "cyan", "blue", "pink"]:
            r_d, g_d, b_d = tm.hex_to_rgb(sem[name])
            r_l, g_l, b_l = tm.hex_to_rgb(sem_light[name])
            self.assertLess(tm.rgb_to_oklch(r_l, g_l, b_l)[0], tm.rgb_to_oklch(r_d, g_d, b_d)[0])

        light_pal = tm.get_chameleon_fallback("chameleon-light")
        light_ansi = tm.resolve_ansi_palette(light_pal)["palette"]
        # Light ANSI color0 (black) must stay dark and readable like GNOME Light / Lume Original Light.
        self.assertEqual(light_ansi[0].lower(), light_pal["colors"]["foreground"].lower())
        self.assertNotEqual(light_ansi[0].lower(), light_ansi[8].lower())
        self.assertNotEqual(light_ansi[0].lower(), light_ansi[15].lower())

    def test_chameleon_variants_palette_extraction(self):
        import tempfile
        from PIL import Image

        with tempfile.TemporaryDirectory() as tmpdir:
            img_path = Path(tmpdir) / "test_wallpaper.png"
            img = Image.new("RGB", (64, 64), color=(30, 80, 180))
            img.save(img_path)

            for variant in ["chameleon", "chameleon-light", "chameleon-oled"]:
                palette = tm.extract_chameleon_palette(img_path, target_variant=variant)
                self.assertEqual(palette["id"], variant)
                self.assertIn("colors", palette)
                colors = palette["colors"]
                for ext_key in [
                    "surfaceElevated", "surfaceSelected", "border", "borderSubtle",
                    "textMuted", "textDisabled", "accentMuted",
                    "surfaceContainerLowest", "surfaceContainerLow", "surfaceContainer",
                    "surfaceContainerHigh", "surfaceContainerHighest", "outlineVariant",
                    "secondaryContainer", "onSecondaryContainer", "error",
                    "errorContainer", "onErrorContainer",
                ]:
                    self.assertIn(ext_key, colors, f"Variant '{variant}' missing key '{ext_key}'")
                for foreground, background in [
                    ("onSurface", "surfaceContainerHigh"),
                    ("onSurfaceVariant", "surfaceContainerHigh"),
                    ("onPrimary", "primary"),
                    ("onPrimaryContainer", "primaryContainer"),
                    ("onSecondaryContainer", "secondaryContainer"),
                    ("onErrorContainer", "errorContainer"),
                ]:
                    ratio = contrast_ratio(colors[foreground], colors[background])
                    self.assertGreaterEqual(
                        ratio, 4.5,
                        f"{variant} {foreground}/{background} contrast is {ratio:.2f}:1",
                    )
            variants = tm.get_cached_variants()
            self.assertEqual(variants["chameleon"]["colors"]["primary"], variants["chameleon-oled"]["colors"]["primary"])
            self.assertEqual(variants["chameleon-oled"]["colors"]["backgroundOpaque"], "#000000")
            self.assertEqual(variants["chameleon-light"]["category"], "light")

    def test_builtin_theme_text_contrast_on_card_surfaces(self):
        for theme_id, theme in tm.THEMES.items():
            if theme_id.startswith("chameleon"):
                continue
            colors = theme["colors"]
            card_surface = colors.get("surfaceContainerHigh", colors["surfaceHover"])
            ratio = contrast_ratio(colors["foreground"], card_surface)
            self.assertGreaterEqual(
                ratio, 4.5,
                f"{theme_id} foreground/card surface contrast is {ratio:.2f}:1",
            )

    def test_compute_top_luminance(self):
        from PIL import Image
        img_dark = Image.new("RGB", (100, 100), color=(10, 10, 10))
        lum_dark = tm.compute_top_luminance(img_dark)
        self.assertLess(lum_dark, 0.2)

        img_bright = Image.new("RGB", (100, 100), color=(240, 240, 240))
        lum_bright = tm.compute_top_luminance(img_bright)
        self.assertGreater(lum_bright, 0.8)

    def test_color_helpers(self):
        self.assertEqual(tm.hex_to_rgb_tuple("#89b4fa"), (137, 180, 250))
        self.assertEqual(tm.hex_to_rgb_tuple("fff"), (255, 255, 255))
        self.assertEqual(tm.to_hyprlang_rgb("#89b4fa"), "rgb(137, 180, 250)")
        self.assertEqual(tm.to_hyprlang_rgba("#89b4fa", 0.6), "rgba(137, 180, 250, 0.60)")
        self.assertEqual(tm.to_hyprland_hex_rgba("#89b4fa", "ee"), "rgba(89b4faee)")

    def test_sync_hyprland_theme(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmpdir:
            sample_palette = tm.THEMES["catppuccin-mocha"]
            cache_dir = Path(tmpdir) / "hypr"
            ok = tm.sync_hyprland_theme(sample_palette, cache_dir=cache_dir)
            self.assertTrue(ok)
            lua_file = cache_dir / "theme.lua"
            self.assertTrue(lua_file.is_file())
            content = lua_file.read_text(encoding="utf-8")
            self.assertIn("active_border = \"rgba(89b4faee)\"", content)
            self.assertIn("inactive_border = \"rgba(31324488)\"", content)
            self.assertIn("group_border_active = \"rgba(89b4faee)\"", content)
            self.assertIn("group_border_inactive = \"rgba(31324488)\"", content)
            self.assertIn("groupbar_active = \"rgba(89b4faee)\"", content)
            self.assertIn("groupbar_inactive = \"rgba(313244e8)\"", content)
            self.assertIn("groupbar_text_active = \"rgba(1e1e2eff)\"", content)
            self.assertIn("groupbar_text_inactive = \"rgba(cdd6f4ff)\"", content)

    def test_sync_hyprland_live_eval_has_balanced_config_table(self):
        import tempfile
        from types import SimpleNamespace

        with tempfile.TemporaryDirectory() as tmpdir:
            cache_dir = Path(tmpdir) / "hypr"
            with patch.object(tm, "is_hyprland_session", return_value=True), \
                 patch.object(tm.shutil, "which", return_value="/usr/bin/hyprctl"), \
                 patch.object(tm, "check_standalone_write_permission", return_value=(True, False, None)), \
                 patch.object(tm, "save_ownership_record"), \
                 patch.object(tm, "record_adapter"), \
                 patch.object(tm.subprocess, "run", return_value=SimpleNamespace(returncode=0)) as run:
                self.assertTrue(tm.sync_hyprland_theme(tm.THEMES["catppuccin-mocha"], cache_dir=cache_dir))

            eval_cmd = run.call_args.args[0][2]
            self.assertTrue(eval_cmd.startswith("hl.config({"))
            self.assertTrue(eval_cmd.endswith("} } })"), eval_cmd)
            self.assertIn('groupbar = { col = { active = "rgba(89b4faee)"', eval_cmd)
            self.assertIn('text_color = "rgba(1e1e2eff)"', eval_cmd)

    def test_sync_hyprlock_theme(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmpdir:
            sample_palette = tm.THEMES["catppuccin-mocha"]
            cache_dir = Path(tmpdir) / "hypr"
            ok = tm.sync_hyprlock_theme(sample_palette, cache_dir=cache_dir)
            self.assertTrue(ok)
            conf_file = cache_dir / "hyprlock_colors.conf"
            self.assertTrue(conf_file.is_file())
            content = conf_file.read_text(encoding="utf-8")
            self.assertIn("$accent = rgba(137, 180, 250, 0.60)", content)
            self.assertIn("$surface = rgba(49, 50, 68, 0.90)", content)
            self.assertIn("$font = rgb(205, 214, 244)", content)
            self.assertIn("$check = rgba(166, 227, 161, 1.00)", content)
            self.assertIn("$fail = rgba(243, 139, 168, 1.00)", content)

    def test_apply_all_adapters(self):
        import subprocess as _sp
        import tempfile
        from unittest.mock import patch as _patch
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp_path = Path(tmpdir)
            cfg = tmp_path / "ghostty_config"
            cfg.write_text("theme = Catppuccin Mocha\n", encoding="utf-8")
            ghostty_themes = tmp_path / "ghostty_themes"
            hypr_cache = tmp_path / "hypr"
            fastfetch_config = tm.FASTFETCH_CONFIG_PATH
            fastfetch_config.parent.mkdir(parents=True)
            fastfetch_config.write_text('''{
  "logo": { "color": { "1": "#000000", "2": "#000000" } },
  "display": { "color": { "keys": "#000000", "title": "#000000" } }
}
''', encoding="utf-8")

            sample_palette = tm.THEMES["tokyo-night"]
            _fake_ok = _sp.CompletedProcess(args=[], returncode=0, stdout="", stderr="")
            with _patch.object(tm.subprocess, "run", return_value=_fake_ok):
                adapters = tm.apply_all_adapters(
                    "tokyo-night",
                    sample_palette,
                    ghostty_config=cfg,
                    ghostty_themes_dir=ghostty_themes,
                    hypr_cache_dir=hypr_cache,
                    gtk_config_home=Path(self._tmpdir.name) / "home" / ".config",
                    gtk_themes_dir=Path(self._tmpdir.name) / "home" / ".themes",
                    btop_config_home=Path(self._tmpdir.name) / "home" / ".config",
                    qt_config_home=Path(self._tmpdir.name) / "home" / ".config",
                    enabled_adapters={aid: True for aid in tm.EXTERNAL_ADAPTER_IDS},
                )
            self.assertTrue(adapters["lume-shell"])
            self.assertTrue(adapters["kitty"])
            self.assertTrue(adapters["ghostty"])
            self.assertTrue(adapters["hyprland"])
            self.assertTrue(adapters["hyprlock"])
            self.assertTrue(adapters["gtk"])
            self.assertTrue(adapters["fastfetch"])
            self.assertTrue(tm.adapter_in_sync("fastfetch", "tokyo-night", sample_palette))
            fastfetch_text = fastfetch_config.read_text(encoding="utf-8")
            self.assertIn(sample_palette["colors"]["accent"], fastfetch_text)
            self.assertIn(sample_palette["colors"]["cyan"], fastfetch_text)
            self.assertIn(sample_palette["colors"]["pink"], fastfetch_text)

    def test_sync_kitty_theme_writes_palette_and_runtime_config(self):
        palette = tm.THEMES["tokyo-night"]
        config_path = tm.KITTY_CONFIG_PATH
        theme_file = tm.KITTY_THEME_FILE

        with patch.object(tm, "reload_kitty_config", return_value=True) as reload_config:
            self.assertTrue(tm.sync_kitty_theme("tokyo-night", palette=palette))
            reload_config.assert_called_once_with()
        config = config_path.read_text(encoding="utf-8")
        colors = theme_file.read_text(encoding="utf-8")
        self.assertIn("allow_remote_control socket-only", config)
        self.assertIn("listen_on unix:${XDG_RUNTIME_DIR}/lume-shell-kitty-{kitty_pid}", config)
        self.assertIn("include " + str(theme_file), config)
        self.assertIn("foreground #c0caf5", colors)
        self.assertIn("background #1a1b26", colors)
        self.assertIn("color15 #c0caf5", colors)
        self.assertTrue(tm.verify_adapter("kitty", "tokyo-night", palette))

        first_config = config_path.read_text(encoding="utf-8")
        self.assertTrue(tm.sync_kitty_theme("tokyo-night", palette=palette))
        self.assertEqual(config_path.read_text(encoding="utf-8"), first_config)

        runtime_dir = tm.KITTY_RUNTIME_DIR
        runtime_dir.mkdir(parents=True)
        (runtime_dir / "lume-shell-kitty-1234").touch()
        from subprocess import CompletedProcess
        completed = CompletedProcess(args=[], returncode=0)
        with patch.object(tm.shutil, "which", return_value="/usr/bin/kitten"), \
             patch.object(tm.subprocess, "run", return_value=completed) as run:
            self.assertTrue(tm.sync_kitty_theme("tokyo-night", palette=palette))
        command = run.call_args.args[0]
        self.assertEqual(command[1:3], ["@", "--to"])
        self.assertIn("set-colors", command)
        self.assertIn("--all", command)
        self.assertIn("--configured", command)

    def test_reload_kitty_config_signals_user_instances(self):
        import signal
        from subprocess import CompletedProcess
        completed = CompletedProcess(args=[], returncode=0, stdout="1234\n5678\n", stderr="")
        with patch.object(tm.subprocess, "run", return_value=completed), \
             patch.object(tm.os, "kill") as kill:
            self.assertTrue(tm.reload_kitty_config())
        self.assertEqual(kill.call_args_list, [
            unittest.mock.call(1234, signal.SIGUSR1),
            unittest.mock.call(5678, signal.SIGUSR1),
        ])


    def test_apply_all_adapters_isolates_failures(self):
        with patch.object(tm, "export_canonical_palette"), \
             patch.object(tm, "sync_kitty_theme", side_effect=RuntimeError("unavailable")), \
             patch.object(tm, "sync_ghostty_theme", side_effect=RuntimeError("unavailable")), \
             patch.object(tm, "sync_hyprland_theme", side_effect=RuntimeError("unavailable")), \
             patch.object(tm, "sync_hyprlock_theme", return_value=True), \
             patch.object(tm, "sync_gtk_theme", side_effect=RuntimeError("unavailable")), \
             patch.object(tm, "sync_btop_theme", return_value=True), \
             patch.object(tm, "sync_qt_theme", return_value=True), \
             patch.object(tm, "sync_labwc_theme", side_effect=RuntimeError("unavailable")), \
             patch.object(tm, "sync_fastfetch_theme", return_value=True):
            result = tm.apply_all_adapters(
                "catppuccin-mocha",
                tm.THEMES["catppuccin-mocha"],
                enabled_adapters={aid: True for aid in tm.EXTERNAL_ADAPTER_IDS},
            )

        for adapter in ("kitty", "ghostty", "hyprland", "gtk", "labwc"):
            self.assertFalse(result[adapter], adapter)
        for adapter in ("hyprlock", "btop", "mousepad", "qt", "mango", "fastfetch", "omarchy", "fluxer"):
            self.assertTrue(result[adapter], adapter)

    def test_sync_and_restore_fluxer_theme(self):
        dark = tm.THEMES["catppuccin-mocha"]
        self.assertFalse(tm.FLUXER_THEME_FILE.exists())
        self.assertFalse(tm.adapter_in_sync("fluxer", "catppuccin-mocha", dark))

        self.assertTrue(tm.sync_fluxer_theme("catppuccin-mocha", dark))
        self.assertTrue(tm.FLUXER_THEME_FILE.is_file())
        css = tm.FLUXER_THEME_FILE.read_text(encoding="utf-8")
        self.assertIn(tm.FLUXER_HEADER_PREFIX, css)
        self.assertIn("html.theme-dark", css)
        self.assertIn("--background-primary:", css)
        self.assertIn("--background-secondary:", css)
        self.assertIn("--background-accent:", css)
        self.assertTrue(tm.adapter_in_sync("fluxer", "catppuccin-mocha", dark))

        light = tm.THEMES["catppuccin-latte"]
        self.assertFalse(tm.adapter_in_sync("fluxer", "catppuccin-latte", light))
        self.assertTrue(tm.sync_fluxer_theme("catppuccin-latte", light))
        self.assertIn("html.theme-light", tm.FLUXER_THEME_FILE.read_text(encoding="utf-8"))

        res = tm.restore_adapter_config("fluxer")
        self.assertTrue(res["ok"])
        self.assertFalse(tm.FLUXER_THEME_FILE.exists())

    def test_sync_gtk_theme(self):
        import subprocess as _sp
        from unittest.mock import patch as _patch
        base = Path(self._tmpdir.name) / "home"
        cfg_home = base / ".config"
        calls = []

        def fake_run(cmd, **kwargs):
            calls.append(cmd)
            return _sp.CompletedProcess(args=cmd, returncode=0, stdout="", stderr="")

        with _patch.object(tm.subprocess, "run", side_effect=fake_run):
            ok = tm.sync_gtk_theme(
                "catppuccin-mocha", tm.THEMES["catppuccin-mocha"],
                config_home=cfg_home,
                themes_dir=base / ".themes")
        self.assertTrue(ok)
        flat = " ".join(" ".join(c) for c in calls)
        self.assertIn("prefer-dark", flat)
        ini = cfg_home / "gtk-3.0" / "settings.ini"
        self.assertTrue(ini.is_file())
        content = ini.read_text(encoding="utf-8")
        self.assertIn("gtk-theme-name", content)
        self.assertIn("lume-shell-catppuccin-mocha", content)
        self.assertTrue(tm.adapter_in_sync(
            "gtk", "catppuccin-mocha", tm.THEMES["catppuccin-mocha"]))
        # light pede esquema claro sem quebrar quando nada instalado
        with _patch.object(tm.subprocess, "run", side_effect=fake_run):
            ok_light = tm.sync_gtk_theme(
                "catppuccin-latte", tm.THEMES["catppuccin-latte"],
                config_home=cfg_home,
                themes_dir=base / ".themes")
        self.assertTrue(ok_light)
        self.assertIn("prefer-light", " ".join(" ".join(c) for c in calls))

    def test_sync_gtk_theme_bounces_same_theme_name_for_reload(self):
        import subprocess as _sp
        from unittest.mock import patch as _patch
        base = Path(self._tmpdir.name) / "home"
        cfg_home = base / ".config"
        set_calls = []

        def fake_run(cmd, **kwargs):
            if cmd[:3] == ["gsettings", "list-keys", "org.gnome.desktop.interface"]:
                return _sp.CompletedProcess(
                    args=cmd, returncode=0,
                    stdout="color-scheme\ngtk-theme\naccent-color\n", stderr="",
                )
            if cmd[:4] == ["gsettings", "get", "org.gnome.desktop.interface", "gtk-theme"]:
                return _sp.CompletedProcess(args=cmd, returncode=0, stdout="'chameleon'\n", stderr="")
            if cmd[:3] == ["gsettings", "set", "org.gnome.desktop.interface"]:
                set_calls.append((cmd[3], cmd[4]))
            return _sp.CompletedProcess(args=cmd, returncode=0, stdout="", stderr="")

        with _patch.object(tm.shutil, "which", return_value="/usr/bin/gsettings"), \
             _patch.object(tm.subprocess, "run", side_effect=fake_run):
            ok = tm.sync_gtk_theme(
                "chameleon", tm.THEMES["catppuccin-mocha"],
                config_home=cfg_home,
                themes_dir=base / ".themes")
        self.assertTrue(ok)
        theme_sets = [val for key, val in set_calls if key == "gtk-theme"]
        self.assertEqual(theme_sets, ["Adwaita", "chameleon"])

    def test_generate_gtk_chameleon_theme(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmpdir:
            tdir = Path(tmpdir) / "themes"
            out = tm.generate_gtk_chameleon_theme(
                palette=tm.THEMES["catppuccin-mocha"], themes_dir=tdir)
            for rel in ["gtk-3.0/gtk.css", "gtk-3.0/gtk-dark.css",
                        "gtk-4.0/gtk.css", "gtk-4.0/gtk-dark.css",
                        "index.theme"]:
                self.assertTrue((out / rel).is_file(), rel)
            css = (out / "gtk-3.0" / "gtk.css").read_text(encoding="utf-8")
            # Cores da paleta presentes e chaves balanceadas
            for hx in ["#1e1e2e", "#cdd6f4", "#89b4fa"]:
                self.assertIn(hx, css)
            # Nemo/list selections and menu/checkbox controls remain styled.
            self.assertIn("@define-color selected_bg_color #89b4fa;", css)
            self.assertIn("menubar > menuitem", css)
            self.assertIn("menu menuitem", css)
            self.assertIn("check-symbolic.svg", css)
            self.assertIn("treeview.view:selected:backdrop", css)
            self.assertIn("textview text", css)
            self.assertIn("textview > text", css)
            self.assertIn("textview border", css)
            self.assertIn(".view", css)
            self.assertIn("notebook > header", css)
            self.assertIn("notebook tab:checked", css)
            self.assertIn("box-shadow: inset 0 -2px #89b4fa;", css)
            self.assertIn("iconview.view:selected:backdrop", css)
            self.assertIn(".view row:selected:backdrop", css)
            self.assertIn(".nemo-canvas-item:selected", css)
            self.assertIn(".nemo-canvas-item:selected:backdrop", css)
            self.assertIn(".rubberband", css)
            self.assertEqual(css.count("{"), css.count("}"))
            self.assertNotIn("__QS_", css)

    def test_sync_btop_theme(self):
        base = Path(self._tmpdir.name) / "home"
        home = base / ".config"
        (home / "btop").mkdir(parents=True, exist_ok=True)
        (home / "btop" / "btop.conf").write_text(
            '# btop config\ncolor_theme = "Default"\n', encoding="utf-8")
        ok = tm.sync_btop_theme(
            "catppuccin-mocha", tm.THEMES["catppuccin-mocha"],
            config_home=home)
        self.assertTrue(ok)
        theme_file = home / "btop" / "themes" / "chameleon.theme"
        self.assertTrue(theme_file.is_file())
        content = theme_file.read_text(encoding="utf-8")
        self.assertIn('theme_bg="#1e1e2e"', content)
        self.assertIn('hi_fg="#89b4fa"', content)
        conf = (home / "btop" / "btop.conf").read_text(encoding="utf-8")
        self.assertIn('color_theme = "chameleon"', conf)
        self.assertTrue(tm.adapter_in_sync(
            "btop", "catppuccin-mocha", tm.THEMES["catppuccin-mocha"]))
        # Sem conf: gera o tema mas relata fora de sync
        home2 = base / "emptyhome" / ".config"
        self.assertFalse(tm.sync_btop_theme(
            "catppuccin-mocha", tm.THEMES["catppuccin-mocha"],
            config_home=home2))
        self.assertTrue((home2 / "btop" / "themes" / "chameleon.theme").is_file())

    def test_sync_and_restore_mousepad_theme(self):
        data_home = Path(self._tmpdir.name) / "data"
        gsettings_state = {"scheme": "oblivion"}

        def fake_get():
            return gsettings_state["scheme"]

        def fake_set(val):
            gsettings_state["scheme"] = val
            return True

        with patch.object(tm, "_gsettings_get_mousepad_scheme", side_effect=fake_get), \
             patch.object(tm, "_gsettings_set_mousepad_scheme", side_effect=fake_set), \
             patch.object(tm.shutil, "which", return_value="/usr/bin/fake"):
            ok = tm.sync_mousepad_theme(
                "catppuccin-mocha",
                tm.THEMES["catppuccin-mocha"],
                data_home=data_home,
            )
            self.assertTrue(ok)
            xml_file = data_home / "gtksourceview-4" / "styles" / "chameleon.xml"
            self.assertTrue(xml_file.is_file())
            xml_txt = xml_file.read_text(encoding="utf-8")
            self.assertIn("Lume Shell Theme Manager", xml_txt)
            self.assertIn('#1e1e2e', xml_txt)
            self.assertIn('#89b4fa', xml_txt)
            self.assertEqual(gsettings_state["scheme"], "chameleon")

            with patch.dict(os.environ, {"XDG_DATA_HOME": str(data_home)}):
                self.assertTrue(tm.adapter_in_sync("mousepad", "catppuccin-mocha", tm.THEMES["catppuccin-mocha"]))
                res = tm.restore_adapter_config("mousepad")
                self.assertTrue(res["ok"])
                self.assertFalse(xml_file.exists())
                self.assertEqual(gsettings_state["scheme"], "oblivion")

    def test_mousepad_adopts_legacy_lume_xml_but_preserves_user_xml(self):
        data_home = Path(self._tmpdir.name) / "data"
        xml_file = data_home / "gtksourceview-4" / "styles" / "chameleon.xml"
        xml_file.parent.mkdir(parents=True, exist_ok=True)
        user_xml = '<?xml version="1.0"?>\n<style-scheme id="chameleon" name="Mine">\n  <description>Inspired by Lume Shell</description>\n</style-scheme>\n'
        xml_file.write_text(user_xml, encoding="utf-8")
        with patch.object(tm, "_gsettings_get_mousepad_scheme", return_value="oblivion"), \
             patch.object(tm, "_gsettings_set_mousepad_scheme", return_value=True):
            self.assertFalse(tm.sync_mousepad_theme("catppuccin-mocha", tm.THEMES["catppuccin-mocha"], data_home=data_home))
            self.assertEqual(xml_file.read_text(encoding="utf-8"), user_xml)

            legacy_lume_xml = (
                '<?xml version="1.0" encoding="UTF-8"?>\n'
                '<style-scheme id="chameleon" name="Chameleon" version="1.0">\n'
                '  <author>Lume Shell</author>\n'
                '  <description>Matched to the active Lume Shell Chameleon palette</description>\n'
                '</style-scheme>\n'
            )
            xml_file.write_text(legacy_lume_xml, encoding="utf-8")
            self.assertTrue(tm.sync_mousepad_theme("catppuccin-mocha", tm.THEMES["catppuccin-mocha"], data_home=data_home))
            self.assertIn("#1e1e2e", xml_file.read_text(encoding="utf-8"))

    def test_sync_qt_theme_does_not_activate_kvantum(self):
        base = Path(self._tmpdir.name) / "home"
        cfg = base / ".config"
        kv = cfg / "Kvantum"
        kv.mkdir(parents=True)
        kv_config = kv / "kvantum.kvconfig"
        kv_config.write_text("[General]\ntheme=user-theme\n", encoding="utf-8")
        (cfg / "qt6ct").mkdir(parents=True)
        qt_conf = cfg / "qt6ct" / "qt6ct.conf"
        qt_conf.write_text("[Appearance]\nstyle=kvantum\n", encoding="utf-8")
        ok = tm.sync_qt_theme("catppuccin-mocha", tm.THEMES["catppuccin-mocha"], config_home=cfg)
        self.assertTrue(ok)
        self.assertFalse((kv / "chameleon").exists())
        self.assertEqual(kv_config.read_text(encoding="utf-8"), "[General]\ntheme=user-theme\n")
        colors_text = qt_conf.read_text(encoding="utf-8")
        self.assertIn("style=kvantum", colors_text)
        self.assertIn("Chameleon.colors", colors_text)
        self.assertTrue(tm.adapter_in_sync("qt", "catppuccin-mocha", tm.THEMES["catppuccin-mocha"]))
        with patch("theme_system.qt_environment._qt_plugin_dirs", return_value=([], [])):
            self.assertFalse(tm.sync_qt_theme("catppuccin-mocha", tm.THEMES["catppuccin-mocha"], config_home=base / "nocfg"))

    def test_breeze_colors_roles(self):
        txt = tm.build_breeze_colors(tm.THEMES["catppuccin-mocha"])
        self.assertIn("[Colors:Window]", txt)
        self.assertIn("[Colors:Selection]", txt)
        # Papéis breeze com matizes chameleon (mocha aqui)
        self.assertIn("BackgroundNormal=30, 30, 46", txt)
        self.assertIn("BackgroundNormal=137, 180, 250", txt)  # seleção = accent
        self.assertIn("ForegroundNormal=205, 214, 244", txt)

    def test_libadwaita_recolor(self):
        css = tm.libadwaita_recolor_css(tm.THEMES["catppuccin-mocha"])
        for var in ["@define-color accent_bg_color #89b4fa;",
                    "@define-color window_bg_color #1e1e2e;",
                    f"@define-color view_bg_color {tm.desaturate_hex('#313244')};",
                    "@define-color error_bg_color #f38ba8;"]:
            self.assertIn(var, css)
        self.assertEqual(tm._accent_color_name("#89b4fa"), "blue")
        self.assertEqual(tm._accent_color_name("#a6e3a1"), "green")
        self.assertEqual(tm._accent_color_name("#f5c2e7"), "pink")
        # Mesmo mapa de papéis do template GTK3: headerbar mantle, card surface
        self.assertIn(
            f"@define-color headerbar_bg_color {tm.desaturate_hex(tm.darken_hex('#1e1e2e', 0.035))};",
            css)
        self.assertIn(
            f"@define-color card_bg_color {tm.desaturate_hex('#313244')};",
            css)
        # Neutro de verdade: saturação cai, luminosidade fica
        import colorsys as _cs
        r, g, b = tm.hex_to_rgb(tm.desaturate_hex('#1f2111'))
        _, _, s_new = _cs.rgb_to_hls(r / 255, g / 255, b / 255)
        r, g, b = tm.hex_to_rgb('#1f2111')
        _, _, s_old = _cs.rgb_to_hls(r / 255, g / 255, b / 255)
        self.assertLess(s_new, s_old)

    def test_adapter_verify_reads_destinations(self):
        import tempfile
        from unittest.mock import patch as _patch
        from pathlib import Path as _Path
        with tempfile.TemporaryDirectory() as tmpdir:
            t = _Path(tmpdir)
            (t / ".config" / "ghostty").mkdir(parents=True)
            (t / ".config" / "ghostty" / "config").write_text(
                "theme = Dracula\n", encoding="utf-8")
            (t / ".cache" / "hypr").mkdir(parents=True)
            (t / ".cache" / "hypr" / "theme.lua").write_text(
                'active_border = "rgba(bd93f9ee)"\n', encoding="utf-8")
            (t / ".cache" / "hypr" / "hyprlock_colors.conf").write_text(
                "$accent = rgba(189, 147, 249, 0.60)\n", encoding="utf-8")
            (t / ".config" / "gtk-3.0").mkdir(parents=True)
            (t / ".config" / "gtk-3.0" / "settings.ini").write_text(
                "[Settings]\ngtk-theme-name = lume-shell-dracula\n",
                encoding="utf-8")
            (t / ".themes" / "lume-shell-dracula" / "gtk-3.0").mkdir(parents=True)
            (t / ".themes" / "lume-shell-dracula" / "gtk-3.0" / "gtk.css").write_text(
                "button:active { background: #bd93f9; }\n", encoding="utf-8")
            (t / ".config" / "btop").mkdir(parents=True)
            (t / ".config" / "btop" / "btop.conf").write_text(
                'color_theme = "chameleon"\n', encoding="utf-8")
            (t / ".config" / "btop" / "themes").mkdir(parents=True)
            (t / ".config" / "btop" / "themes" / "chameleon.theme").write_text(
                'hi_fg="#bd93f9"\n', encoding="utf-8")
            (t / ".config" / "qt6ct").mkdir(parents=True)
            (t / ".config" / "qt6ct" / "qt6ct.conf").write_text(
                "style=breeze\n", encoding="utf-8")
            (t / ".config" / "qt6ct" / "colors").mkdir(parents=True)
            (t / ".config" / "qt6ct" / "colors" / "Chameleon.colors").write_text(
                "[Colors:Selection]\nBackgroundNormal=189, 147, 249\n",
                encoding="utf-8")
            env = {"XDG_CONFIG_HOME": str(t / ".config"),
                   "XDG_CACHE_HOME": str(t / ".cache")}
            with _patch.dict("os.environ", env), \
                 _patch.object(_Path, "home", return_value=t):
                dracula = tm.THEMES["dracula"]
                # Fixtures nos paths que o verify realmente lê (globais).
                tm.GHOSTTY_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
                tm.GHOSTTY_CONFIG_PATH.write_text(
                    "theme = Dracula\n", encoding="utf-8")
                tm.HYPR_THEME_LUA.parent.mkdir(parents=True, exist_ok=True)
                colors = dracula["colors"]
                active_text = colors.get("onPrimary") or tm._readable_on(colors["accent"])
                tm.HYPR_THEME_LUA.write_text(
                    "\n".join((
                        f'groupbar_active = "{tm.to_hyprland_hex_rgba(colors["accent"], "ee")}"',
                        f'groupbar_inactive = "{tm.to_hyprland_hex_rgba(colors["surface"], "e8")}"',
                        f'groupbar_text_active = "{tm.to_hyprland_hex_rgba(active_text, "ff")}"',
                        f'groupbar_text_inactive = "{tm.to_hyprland_hex_rgba(colors["foreground"], "ff")}"',
                    )) + "\n", encoding="utf-8")
                tm.HYPRLOCK_COLORS_CONF.write_text(
                    "$accent = rgba(189, 147, 249, 0.60)\n", encoding="utf-8")
                self.assertTrue(tm.verify_adapter("ghostty", "dracula", dracula))
                self.assertTrue(tm.verify_adapter("hyprland", "dracula", dracula))
                self.assertTrue(tm.verify_adapter("hyprlock", "dracula", dracula))
                self.assertTrue(tm.verify_adapter("gtk", "dracula", dracula))
                self.assertTrue(tm.verify_adapter("btop", "dracula", dracula))
                self.assertTrue(tm.verify_adapter("qt", "dracula", dracula))
                other = dict(dracula)
                other["colors"] = dict(dracula["colors"], accent="#000000")
                self.assertFalse(tm.verify_adapter("hyprland", "dracula", other))
                self.assertFalse(tm.verify_adapter("ghostty", "unknown-xyz", dracula))

    def test_generate_gtk_template_recolor(self):
        import tempfile
        from unittest.mock import patch as _patch
        with tempfile.TemporaryDirectory() as tmpdir:
            t = Path(tmpdir)
            tpl = t / "tpl" / "catppuccin-mocha-pink-standard-default"
            for version in ("gtk-3.0", "gtk-4.0"):
                vdir = tpl / version
                vdir.mkdir(parents=True)
                (vdir / "gtk.css").write_text(
                    "window { background-color: #1e1e2e; color: #cdd6f4; }\n"
                    "button:active { background-color: #f5c2e7; }\n"
                    "box { border-color: rgba(239, 241, 245, 0.12); }\n",
                    encoding="utf-8")
            with _patch.object(tm, "_find_gtk_template", return_value=tpl), \
                 _patch.object(tm, "GTK_THEMES_DIR", t / "out"):
                out = tm.generate_gtk_chameleon_theme(
                    palette=tm.THEMES["catppuccin-mocha"])
            css = (out / "gtk-3.0" / "gtk.css").read_text(encoding="utf-8")
            self.assertIn("#1e1e2e", css)  # mocha base == mocha palette bg
            self.assertIn("rgba(205, 214, 244, 0.12)", css)
            # Accent aplicado no lugar do rosa do template
            self.assertNotIn("#f5c2e7", css.replace("#89b4fa", ""))
            self.assertIn("#89b4fa", css)

    def test_gtk_theme_dir_uses_canonical_xdg_path_for_legacy_symlink(self):
        import tempfile
        from unittest.mock import patch as _patch
        with tempfile.TemporaryDirectory() as tmpdir:
            home = Path(tmpdir) / "home"
            canonical = home / ".local" / "share" / "themes"
            canonical.mkdir(parents=True)
            (home / ".themes").symlink_to(canonical)
            with _patch.object(tm.Path, "home", return_value=home), \
                 _patch.dict(tm.os.environ, {"XDG_DATA_HOME": str(home / ".local" / "share")}):
                self.assertEqual(tm._resolve_gtk_themes_dir(), canonical)

    def test_gtk_theme_dir_respects_custom_xdg_data_home_without_legacy_dir(self):
        import tempfile
        from unittest.mock import patch as _patch
        with tempfile.TemporaryDirectory() as tmpdir:
            home = Path(tmpdir) / "home"
            xdg_themes = Path(tmpdir) / "custom-data" / "themes"
            with _patch.object(tm.Path, "home", return_value=home), \
                 _patch.dict(tm.os.environ, {"XDG_DATA_HOME": str(xdg_themes.parent)}):
                self.assertFalse((home / ".themes").exists())
                self.assertEqual(tm._resolve_gtk_themes_dir(), xdg_themes)

    def test_generate_gtk_per_theme_and_svg_recolor(self):
        import tempfile
        from unittest.mock import patch as _patch
        with tempfile.TemporaryDirectory() as tmpdir:
            t = Path(tmpdir)
            tpl = t / "tpl"
            (tpl / "gtk-3.0" / "assets").mkdir(parents=True)
            (tpl / "gtk-4.0").mkdir(parents=True)
            (tpl / "gtk-3.0" / "gtk.css").write_text(
                "button:active { background-color: #f5c2e7; }\n", encoding="utf-8")
            (tpl / "gtk-4.0" / "gtk.css").write_text(
                "button:active { background-color: #f5c2e7; }\n", encoding="utf-8")
            (tpl / "gtk-3.0" / "assets" / "check.svg").write_text(
                '<svg><rect fill="#f5c2e7"/></svg>', encoding="utf-8")
            with _patch.object(tm, "_find_gtk_template", return_value=tpl):
                with _patch.object(tm, "GTK_THEMES_DIR", t / "out"):
                    out = tm.generate_gtk_chameleon_theme(
                        palette=tm.THEMES["dracula"], name="lume-shell-dracula")
            self.assertEqual(out.name, "lume-shell-dracula")
            svg = (out / "gtk-3.0" / "assets" / "check.svg").read_text(encoding="utf-8")
            self.assertNotIn("#f5c2e7", svg)
            self.assertIn("#bd93f9", svg)

    def test_sync_gtk_chameleon_generates_and_selects(self):
        import subprocess as _sp
        import tempfile
        from unittest.mock import patch as _patch
        with tempfile.TemporaryDirectory() as tmpdir:
            t = Path(tmpdir)
            calls = []

            def fake_run(cmd, **kwargs):
                calls.append(cmd)
                return _sp.CompletedProcess(args=cmd, returncode=0, stdout="", stderr="")

            with _patch.object(tm.subprocess, "run", side_effect=fake_run):
                ok = tm.sync_gtk_theme(
                    "chameleon-oled", tm.get_chameleon_fallback("chameleon-oled"),
                    config_home=t / "cfg", themes_dir=t / "themes")
            self.assertTrue(ok)
            self.assertTrue((t / "themes" / "chameleon" / "gtk-3.0" / "gtk.css").is_file())
            ini = (t / "cfg" / "gtk-3.0" / "settings.ini").read_text(encoding="utf-8")
            self.assertIn("gtk-theme-name = chameleon", ini)

    def test_sync_omarchy_theme_exports_dark_and_light_colors_toml(self):
        import tomllib
        colors_file = tm.OMARCHY_COLORS_PATH

        dark = tm.THEMES["tokyo-night"]
        self.assertTrue(tm.sync_omarchy_theme("tokyo-night", dark))
        self.assertTrue(tm.adapter_in_sync("omarchy", "tokyo-night", dark))
        parsed_dark = tomllib.loads(colors_file.read_text(encoding="utf-8"))
        self.assertEqual(parsed_dark["mode"], "dark")
        self.assertEqual(parsed_dark["accent"], dark["colors"]["accent"])
        self.assertEqual(parsed_dark["background"], dark["colors"]["backgroundOpaque"])
        self.assertEqual(parsed_dark["foreground"], dark["colors"]["foreground"])
        for key in (
            "dark_background", "darker_background", "lighter_background",
            "dark_foreground", "light_foreground", "bright_foreground",
            "selection", "muted", "red", "yellow", "orange", "green",
            "cyan", "blue", "magenta", "brown", "bright_red", "bright_yellow",
            "bright_green", "bright_cyan", "bright_blue", "bright_magenta",
        ):
            self.assertIn(key, parsed_dark)
            self.assertRegex(parsed_dark[key], r"^#[0-9a-fA-F]{6}$")

        light = tm.get_chameleon_fallback("chameleon-light")
        self.assertTrue(tm.sync_omarchy_theme("chameleon-light", light))
        self.assertTrue(tm.adapter_in_sync("omarchy", "chameleon-light", light))
        parsed_light = tomllib.loads(colors_file.read_text(encoding="utf-8"))
        self.assertEqual(parsed_light["mode"], "light")
        self.assertEqual(parsed_light["accent"], light["colors"]["accent"])

        qtengine_file = colors_file.with_name("qtengine.colors")
        self.assertTrue(qtengine_file.is_file())
        qtengine_text = qtengine_file.read_text(encoding="utf-8")
        self.assertIn("[Colors:Window][Inactive]", qtengine_text)
        self.assertIn("[Colors:Selection][Inactive]", qtengine_text)

    def test_sync_qt_theme_with_qtengine(self):
        import json
        cfg = Path(self._tmpdir.name) / "home" / ".config"
        qtengine_conf = cfg / "qtengine" / "config.json"
        qtengine_conf.parent.mkdir(parents=True, exist_ok=True)
        qtengine_conf.write_text('{"misc":{"singleClickActivate":false}}\n', encoding="utf-8")
        kdeglobals = cfg / "kdeglobals"
        kdeglobals.write_text(
            "[KDE]\nwidgetStyle=qt6ct-style\n\n[KFileDialog Settings]\nView Style=DetailTree\n",
            encoding="utf-8",
        )

        dark = tm.THEMES["tokyo-night"]
        self.assertTrue(tm.sync_qt_theme("tokyo-night", dark, config_home=cfg))
        self.assertTrue(tm.adapter_in_sync("qt", "tokyo-night", dark))

        saved = json.loads(qtengine_conf.read_text(encoding="utf-8"))
        self.assertEqual(saved["theme"]["style"], "Fusion")
        self.assertEqual(saved["theme"]["quickStyle"], "Fusion")
        self.assertEqual(saved["theme"]["iconTheme"], "breeze-dark")
        scheme_path = Path(saved["theme"]["colorScheme"])
        self.assertTrue(scheme_path.is_file())
        scheme_text = scheme_path.read_text(encoding="utf-8")
        self.assertIn("[Colors:View][Inactive]", scheme_text)
        self.assertIn("[ColorEffects:Disabled]", scheme_text)

        kde_text = kdeglobals.read_text(encoding="utf-8")
        # Preserve the user's configured widgetStyle rather than silently forcing Breeze.
        self.assertIn("widgetStyle=qt6ct-style", kde_text)
        self.assertIn("Theme=breeze-dark", kde_text)
        self.assertIn("ColorScheme=Lume", kde_text)
        self.assertIn("[Colors:Selection]", kde_text)
        self.assertIn("[KFileDialog Settings]\nView Style=DetailTree", kde_text)

        light = tm.get_chameleon_fallback("chameleon-light")
        self.assertTrue(tm.sync_qt_theme("chameleon-light", light, config_home=cfg))
        saved_light = json.loads(qtengine_conf.read_text(encoding="utf-8"))
        self.assertEqual(saved_light["theme"]["iconTheme"], "breeze")
        self.assertIn("Theme=breeze", kdeglobals.read_text(encoding="utf-8"))

    def test_sync_omarchy_theme_preserves_unmanaged_colors_toml(self):
        colors_file = tm.OMARCHY_COLORS_PATH
        colors_file.parent.mkdir(parents=True, exist_ok=True)
        external = 'mode = "dark"\naccent = "#ffd60a"\n'
        colors_file.write_text(external, encoding="utf-8")

        self.assertFalse(tm.sync_omarchy_theme("tokyo-night", tm.THEMES["tokyo-night"]))
        self.assertEqual(colors_file.read_text(encoding="utf-8"), external)
        self.assertFalse(tm.adapter_in_sync("omarchy", "tokyo-night", tm.THEMES["tokyo-night"]))

    def test_sync_omarchy_renders_templates_and_runs_hooks(self):
        import json
        import stat

        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        themed_dir = cfg_home / "omarchy" / "themed"
        themed_dir.mkdir(parents=True, exist_ok=True)
        (themed_dir / "spotifast.json.tpl").write_text(
            json.dumps({
                "base": "{{ mode }}",
                "window": "{{ background }}",
                "surface": "{{ mix background foreground 50% }}",
                "strip": "{{ accent_strip }}",
                "shadow": "{{ darker_background }}80",
                "unknown": "{{ does_not_exist }}",
            }),
            encoding="utf-8",
        )
        # Symlinked template must be skipped.
        real_outside = Path(self._tmpdir.name) / "outside.tpl"
        real_outside.write_text("ignored", encoding="utf-8")
        (themed_dir / "skip.tpl").symlink_to(real_outside)

        hooks_dir = cfg_home / "omarchy" / "hooks" / "theme-set.d"
        hooks_dir.mkdir(parents=True, exist_ok=True)
        marker = Path(self._tmpdir.name) / "hook-ran.txt"
        ok_hook = hooks_dir / "01-copy"
        ok_hook.write_text(
            f'#!/bin/sh\necho "$1|$OMARCHY_THEME_DIR" > "{marker}"\n',
            encoding="utf-8",
        )
        ok_hook.chmod(ok_hook.stat().st_mode | stat.S_IXUSR)

        non_exec = hooks_dir / "02-skip"
        non_exec.write_text('#!/bin/sh\nexit 1\n', encoding="utf-8")

        fail_hook = hooks_dir / "03-fail"
        fail_hook.write_text('#!/bin/sh\necho "boom" >&2\nexit 1\n', encoding="utf-8")
        fail_hook.chmod(fail_hook.stat().st_mode | stat.S_IXUSR)

        palette = {
            "id": "custom",
            "category": "dark",
            "colors": {
                **tm.THEMES["tokyo-night"]["colors"],
                "backgroundOpaque": "#000000",
                "foreground": "#ffffff",
                "accent": "#112233",
            },
        }
        self.assertTrue(tm.sync_omarchy_theme("custom", palette))

        rendered_path = tm.OMARCHY_COLORS_PATH.with_name("spotifast.json")
        self.assertTrue(rendered_path.is_file())
        self.assertFalse(tm.OMARCHY_COLORS_PATH.with_name("skip").exists())
        rendered = json.loads(rendered_path.read_text(encoding="utf-8"))
        self.assertEqual(rendered["base"], "dark")
        self.assertEqual(rendered["window"], "#000000")
        self.assertEqual(rendered["surface"], "#808080")
        self.assertEqual(rendered["strip"], "112233")
        self.assertTrue(rendered["shadow"].endswith("80"))
        self.assertEqual(rendered["unknown"], "{{ does_not_exist }}")

        self.assertTrue(marker.is_file())
        self.assertEqual(
            marker.read_text(encoding="utf-8").strip(),
            f"custom|{tm.OMARCHY_COLORS_PATH.parent}",
        )
        details = tm.adapter_details_snapshot("custom", palette)["omarchy"]
        self.assertEqual(details["metadata"], {"templates_rendered": 1, "hooks_run": 2})
        self.assertEqual(details["steps"]["reload"], "unverified")
        self.assertTrue(any("03-fail" in w and "boom" in w for w in details["warnings"]))
        self.assertFalse(any("02-skip" in w for w in details["warnings"]))

    def test_sync_omarchy_hook_success_marks_reload_success(self):
        import stat

        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        hooks_dir = cfg_home / "omarchy" / "hooks" / "theme-set.d"
        hooks_dir.mkdir(parents=True, exist_ok=True)
        ok_hook = hooks_dir / "01-ok"
        ok_hook.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        ok_hook.chmod(ok_hook.stat().st_mode | stat.S_IXUSR)

        self.assertTrue(tm.sync_omarchy_theme("tokyo-night", tm.THEMES["tokyo-night"]))
        details = tm.adapter_details_snapshot("tokyo-night", tm.THEMES["tokyo-night"])["omarchy"]
        self.assertEqual(details["steps"]["reload"], "success")
        self.assertEqual(details["warnings"], [])

    def test_sync_omarchy_creates_config_directories(self):
        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        self.assertFalse((cfg_home / "omarchy").exists())

        self.assertTrue(tm.sync_omarchy_theme("tokyo-night", tm.THEMES["tokyo-night"]))
        self.assertTrue((cfg_home / "omarchy" / "themed").is_dir())
        self.assertTrue((cfg_home / "omarchy" / "hooks" / "theme-set.d").is_dir())

    def test_batch_a_curated_official_catalog_and_origin_separation(self):
        self.assertEqual(len(tc.OFFICIAL_THEMES), 17)
        self.assertEqual(len(tc.LEGACY_THEMES), 4)
        for hidden in (
            "tokyo-night",
            "kanagawa",
            "solarized-dark",
            "ghostty",
            "dracula-pro",
            "dracula-pro-blade",
            "dracula-pro-van-helsing",
        ):
            self.assertNotIn(hidden, tc.OFFICIAL_THEMES)

        res = tm.cmd_list()
        self.assertTrue(res["ok"])
        listed_ids = {t["id"] for t in res["themes"]}
        self.assertEqual(listed_ids, set(tc.OFFICIAL_THEMES.keys()))
        self.assertEqual({t["id"] for t in res["legacy_themes"]}, set(tc.LEGACY_THEMES.keys()))

        res_all = tm.cmd_list(include_legacy=True)
        self.assertEqual(
            {t["id"] for t in res_all["themes"]},
            set(tc.OFFICIAL_THEMES.keys()) | set(tc.LEGACY_THEMES.keys()),
        )

    def test_batch_a_proprietary_dracula_pro_removed_and_migrated_safely(self):
        import json as _json
        repo = Path(__file__).resolve().parent.parent
        qml_state = (repo / "services" / "ThemeState.qml").read_text(encoding="utf-8")
        qml_studio = (repo / "launcher" / "ThemePreviewPane.qml").read_text(encoding="utf-8")

        for prop_id in ("dracula-pro", "dracula-pro-blade", "dracula-pro-van-helsing"):
            self.assertNotIn(prop_id, tc.THEMES)
            self.assertNotIn(prop_id, tc.GHOSTTY_THEME_MAP)
            self.assertNotIn(prop_id, qml_state)
            self.assertNotIn(prop_id, qml_studio)

        tm.STATE_DIR.mkdir(parents=True, exist_ok=True)
        raw_saved = _json.dumps({"theme": "dracula-pro-blade"}) + "\n"
        tm.STATE_FILE.write_text(raw_saved, encoding="utf-8")

        got = tm.cmd_get()
        self.assertTrue(got["ok"])
        self.assertEqual(got["current"], "dracula")
        self.assertEqual(got["origin"], "official")
        self.assertEqual(got["resolved_from"], "dracula-pro-blade")
        self.assertTrue(got["migration_notice"])
        # Existing preference file must not be overwritten silently on read.
        self.assertEqual(tm.STATE_FILE.read_text(encoding="utf-8"), raw_saved)

        denied = tm.cmd_set("dracula-pro")
        self.assertFalse(denied["ok"])
        self.assertEqual(denied["suggested"], "dracula")

    def test_batch_a_existing_legacy_oss_theme_preserved_and_listed_when_active(self):
        import json as _json
        tm.STATE_DIR.mkdir(parents=True, exist_ok=True)
        tm.STATE_FILE.write_text(_json.dumps({"theme": "tokyo-night"}) + "\n", encoding="utf-8")

        self.assertEqual(tm.read_current_theme_id(), "tokyo-night")
        got = tm.cmd_get()
        self.assertTrue(got["ok"])
        self.assertEqual(got["current"], "tokyo-night")
        self.assertEqual(got["origin"], "legacy")
        self.assertIsNone(got["migration_notice"])
        self.assertIn("tokyo-night", {t["id"] for t in got["catalog"]["themes"]})

        listed = tm.cmd_list()
        self.assertEqual(listed["current"], "tokyo-night")
        self.assertEqual(listed["origin"], "legacy")
        self.assertIn("tokyo-night", {t["id"] for t in listed["themes"]})

    def test_batch_a_qml_theme_state_avoids_duplicating_legacy_palettes(self):
        repo = Path(__file__).resolve().parent.parent
        qml_state = (repo / "services" / "ThemeState.qml").read_text(encoding="utf-8")
        for legacy_id in ("tokyo-night", "kanagawa", "solarized-dark"):
            self.assertNotIn(legacy_id, qml_state)
        self.assertNotIn('id: "ghostty"', qml_state)
        self.assertIn("catalogThemes", qml_state)
        self.assertIn("catalogFamilies", qml_state)
        self.assertIn("resolvedDynamicPalette", qml_state)

    def test_batch_b_official_catalog_eight_families_seventeen_variants(self):
        families = {entry.get("family") for entry in tc.OFFICIAL_THEMES.values()}
        self.assertEqual(
            families,
            {"lume-original", "chameleon", "catppuccin", "gruvbox", "nord", "rose-pine", "everforest", "dracula"},
        )
        self.assertEqual(len(families), 8)
        self.assertEqual(len(tc.OFFICIAL_THEMES), 17)
        self.assertEqual(tc.DEFAULT_THEME, "lume-original")
        self.assertEqual(tc.OFFICIAL_FAMILIES[0]["id"], "lume-original")
        self.assertEqual(tc.OFFICIAL_FAMILIES[1]["id"], "chameleon")
        for tid, data in tc.OFFICIAL_THEMES.items():
            if not tid.startswith("lume-original"):
                self.assertNotIn("functionalAccents", data)

    def test_batch_b_fresh_default_and_upgrade_preservation(self):
        import json as _json
        self.assertFalse(tm.STATE_FILE.exists())
        fresh = tm.cmd_get()
        self.assertTrue(fresh["ok"])
        self.assertEqual(fresh["current"], "lume-original")
        self.assertEqual(fresh["origin"], "official")

        tm.STATE_DIR.mkdir(parents=True, exist_ok=True)
        for preserved in ("catppuccin-mocha", "nord", "tokyo-night"):
            tm.STATE_FILE.write_text(_json.dumps({"theme": preserved}) + "\n", encoding="utf-8")
            got = tm.cmd_get()
            self.assertEqual(got["current"], preserved)

    def test_batch_b_lume_original_wcag_aa_contrast(self):
        for tid in ("lume-original", "lume-original-light", "lume-original-oled"):
            theme = tc.OFFICIAL_THEMES[tid]
            colors = theme["colors"]
            surfaces = (colors["backgroundOpaque"], colors["surface"], colors["surfaceElevated"])
            for role in ("foreground", "offWhite", "accent"):
                for surf in surfaces:
                    ratio = contrast_ratio(colors[role], surf)
                    self.assertGreaterEqual(ratio, 4.5, f"{tid} {role}/{surf} = {ratio:.2f}:1")
            for role, hex_col in theme["functionalAccents"].items():
                for surf in surfaces:
                    ratio = contrast_ratio(hex_col, surf)
                    self.assertGreaterEqual(ratio, 4.5, f"{tid} functional.{role}/{surf} = {ratio:.2f}:1")

    def test_batch_b_lume_original_ansi_terminal_exports(self):
        tm.GHOSTTY_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.GHOSTTY_CONFIG_PATH.write_text("theme = Catppuccin Mocha\n", encoding="utf-8")
        tm.FASTFETCH_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.FASTFETCH_CONFIG_PATH.write_text(
            '{\n  "logo": {"color": {"1": "#89b4fa", "2": "#94e2d5"}},\n'
            '  "display": {"color": {"keys": "#89b4fa", "title": "#f5c2e7"}}\n}\n',
            encoding="utf-8",
        )

        for tid in ("lume-original", "lume-original-light", "lume-original-oled"):
            palette = tc.OFFICIAL_THEMES[tid]
            ansi = palette["ansi"]
            self.assertEqual(len(ansi["palette"]), 16)
            for idx in range(8):
                self.assertNotEqual(ansi["palette"][idx].lower(), ansi["palette"][idx + 8].lower())

            kitty_txt = tm.kitty_theme_contents(palette)
            self.assertIn(f"cursor {ansi['cursor']}", kitty_txt)
            self.assertIn(f"active_tab_foreground {ansi['activeTabForeground']}", kitty_txt)
            self.assertIn(f"color6 {ansi['palette'][6]}", kitty_txt)

            self.assertTrue(tm.sync_ghostty_theme(tid, palette=palette))
            ghostty_theme = tm.GHOSTTY_THEMES_DIR / tid
            self.assertTrue(ghostty_theme.is_file())
            self.assertIn(f"palette = 5={ansi['palette'][5]}", ghostty_theme.read_text(encoding="utf-8"))
            self.assertTrue(tm.verify_adapter("ghostty", tid, palette))

            self.assertTrue(tm.sync_fastfetch_theme(tid, palette))
            self.assertTrue(tm.verify_adapter("fastfetch", tid, palette))

    def test_batch_b_qml_functional_accents_and_fallback_contract(self):
        repo = Path(__file__).resolve().parent.parent
        theme_qml = (repo / "Theme.qml").read_text(encoding="utf-8")
        qml_state = (repo / "services" / "ThemeState.qml").read_text(encoding="utf-8")
        for token in (
            "navigationAccent",
            "workspaceAccent",
            "mediaAccent",
            "notificationAccent",
            "clockAccent",
            "weatherAccent",
            "powerAccent",
            "networkAccent",
            "updateAccent",
        ):
            self.assertIn(token, theme_qml)
        for tid in ("lume-original", "lume-original-light", "lume-original-oled"):
            self.assertIn(f'"{tid}":', qml_state)
        self.assertIn('property string currentTheme: "lume-original"', qml_state)

    def test_batch_c_gtk_preserves_user_css_and_handles_missing_gsettings_keys(self):
        import subprocess as _sp
        cfg = Path(self._tmpdir.name) / "home" / ".config"
        tdir = Path(self._tmpdir.name) / "home" / ".themes"
        gtk4_css = cfg / "gtk-4.0" / "gtk.css"
        gtk4_css.parent.mkdir(parents=True, exist_ok=True)
        user_rule = "/* user custom rule */\nwindow { border-radius: 10px; }\n"
        gtk4_css.write_text(user_rule, encoding="utf-8")
        gtk3_ini = cfg / "gtk-3.0" / "settings.ini"
        gtk3_ini.parent.mkdir(parents=True, exist_ok=True)
        gtk3_ini.write_text(
            "[Settings]\ngtk-font-name=Adwaita Sans 11\ngtk-icon-theme-name=Papirus\n",
            encoding="utf-8",
        )

        # Schema exists, but optional accent-color key is absent (older GTK/GNOME).
        def fake_run(cmd, **kwargs):
            if cmd[:3] == ["gsettings", "list-keys", "org.gnome.desktop.interface"]:
                return _sp.CompletedProcess(cmd, 0, stdout="color-scheme\ngtk-theme\n", stderr="")
            return _sp.CompletedProcess(cmd, 0, stdout="", stderr="")

        with patch.object(tm.shutil, "which", return_value="/usr/bin/gsettings"), \
             patch.object(tm.subprocess, "run", side_effect=fake_run):
            ok = tm.sync_gtk_theme(
                "lume-original",
                tm.THEMES["lume-original"],
                config_home=cfg,
                themes_dir=tdir,
            )
        self.assertTrue(ok)
        # User gtk.css rule preserved + managed import added cleanly.
        merged_css = gtk4_css.read_text(encoding="utf-8")
        self.assertIn(user_rule.strip(), merged_css)
        self.assertIn('@import url("lume-libadwaita.css");', merged_css)
        self.assertTrue((cfg / "gtk-4.0" / "lume-libadwaita.css").is_file())
        # User fonts and icon theme preserved alongside managed theme selection.
        saved_ini = gtk3_ini.read_text(encoding="utf-8")
        self.assertRegex(saved_ini, r"gtk-font-name\s*=\s*Adwaita Sans 11")
        self.assertRegex(saved_ini, r"gtk-icon-theme-name\s*=\s*Papirus")

        details = tm.adapter_details_snapshot("lume-original", tm.THEMES["lume-original"])
        self.assertIn("gtk3", details)
        self.assertIn("gtk4", details)
        self.assertIn("libadwaita", details)
        self.assertEqual(details["libadwaita"]["status"], "partial")
        self.assertEqual(details["libadwaita"]["steps"]["reload"], "unverified")
        self.assertTrue(any("accent-color" in w for w in details["libadwaita"]["warnings"]))

        # Safe restoration removes only Lume-owned blocks/files & leaves user CSS/fonts intact.
        restored = tm.restore_gtk_managed_config(config_home=cfg)
        self.assertTrue(restored["removed_libadwaita_css"])
        self.assertFalse((cfg / "gtk-4.0" / "lume-libadwaita.css").exists())
        self.assertEqual(gtk4_css.read_text(encoding="utf-8").strip(), user_rule.strip())
        restored_ini = gtk3_ini.read_text(encoding="utf-8")
        self.assertRegex(restored_ini, r"gtk-font-name\s*=\s*Adwaita Sans 11")
        self.assertNotIn("lume-shell-lume-original", restored_ini)

    def test_gtk_paired_breeze_icon_theme_adapts_and_restores(self):
        import subprocess as _sp
        home = Path(self._tmpdir.name) / "home"
        cfg = home / ".config"
        tdir = home / ".local" / "share" / "themes"
        icons_dir = home / ".local" / "share" / "icons"
        for variant in ("breeze", "breeze-dark"):
            (icons_dir / variant).mkdir(parents=True, exist_ok=True)
            (icons_dir / variant / "index.theme").write_text(f"[Icon Theme]\nName={variant}\n", encoding="utf-8")

        gtk3_ini = cfg / "gtk-3.0" / "settings.ini"
        gtk3_ini.parent.mkdir(parents=True, exist_ok=True)
        gtk3_ini.write_text("[Settings]\ngtk-icon-theme-name = breeze-dark\n", encoding="utf-8")

        gsettings_state = {"icon-theme": "'breeze-dark'"}
        def fake_run(cmd, **kwargs):
            if cmd[:3] == ["gsettings", "list-keys", "org.gnome.desktop.interface"]:
                return _sp.CompletedProcess(cmd, 0, stdout="color-scheme\ngtk-theme\nicon-theme\n", stderr="")
            if cmd[:4] == ["gsettings", "get", "org.gnome.desktop.interface", "icon-theme"]:
                return _sp.CompletedProcess(cmd, 0, stdout=gsettings_state["icon-theme"] + "\n", stderr="")
            if cmd[:4] == ["gsettings", "set", "org.gnome.desktop.interface", "icon-theme"]:
                gsettings_state["icon-theme"] = cmd[4]
                return _sp.CompletedProcess(cmd, 0, stdout="", stderr="")
            return _sp.CompletedProcess(cmd, 0, stdout="", stderr="")

        with patch.object(tm.Path, "home", return_value=home), \
             patch.dict(tm.os.environ, {"XDG_DATA_HOME": str(home / ".local" / "share")}), \
             patch.object(tm.shutil, "which", return_value="/usr/bin/gsettings"), \
             patch.object(tm.subprocess, "run", side_effect=fake_run):
            ok = tm.sync_gtk_theme(
                "lume-original-light",
                tm.THEMES["lume-original-light"],
                config_home=cfg,
                themes_dir=tdir,
            )
            self.assertTrue(ok)
            self.assertRegex(gtk3_ini.read_text(encoding="utf-8"), r"(?m)^gtk-icon-theme-name\s*=\s*breeze$")
            self.assertEqual(gsettings_state["icon-theme"], "'breeze'")

            restored = tm.restore_gtk_managed_config(config_home=cfg, themes_dir=tdir)
            self.assertTrue(restored["ok"])
            self.assertRegex(gtk3_ini.read_text(encoding="utf-8"), r"(?m)^gtk-icon-theme-name\s*=\s*breeze-dark$")

    def test_batch_c_deterministic_gtk_template_exclusion(self):
        # Never rely on personal developer themes or re-recolor generated templates.
        self.assertIsNone(tm._find_gtk_template())
        self.assertEqual(tm.pick_gtk_theme("dark"), "Adwaita")
        self.assertEqual(tm.pick_gtk_theme("light"), "Adwaita")

        t = Path(self._tmpdir.name)
        gen_gtk = t / "themes" / "lume-shell-nord"
        for sub in ("gtk-3.0", "gtk-4.0"):
            (gen_gtk / sub).mkdir(parents=True, exist_ok=True)
            (gen_gtk / sub / "gtk.css").write_text("window { color: #ffffff; }\n", encoding="utf-8")
        self.assertIsNone(tm._find_gtk_template(explicit_template=gen_gtk))

    def test_batch_c_qt5_qt6_independent_and_structured_status(self):
        cfg = Path(self._tmpdir.name) / "home" / ".config"
        data_home = Path(self._tmpdir.name) / "home" / ".local" / "share"
        for ver, style in (("qt5ct", "qt5ct-style"), ("qt6ct", "Fusion")):
            d = cfg / ver
            d.mkdir(parents=True, exist_ok=True)
            (d / f"{ver}.conf").write_text(f"[Appearance]\nstyle={style}\n", encoding="utf-8")

        ok = tm.sync_qt_theme(
            "lume-original",
            tm.THEMES["lume-original"],
            config_home=cfg,
            data_home=data_home,
        )
        self.assertTrue(ok)
        self.assertIn("style=qt5ct-style", (cfg / "qt5ct" / "qt5ct.conf").read_text(encoding="utf-8"))
        self.assertIn("style=Fusion", (cfg / "qt6ct" / "qt6ct.conf").read_text(encoding="utf-8"))
        self.assertTrue((cfg / "qt5ct" / "colors" / "Chameleon.colors").is_file())
        self.assertTrue((cfg / "qt6ct" / "colors" / "Chameleon.colors").is_file())
        self.assertTrue((data_home / "color-schemes" / "Lume.colors").is_file())

        details = tm.adapter_details_snapshot("lume-original", tm.THEMES["lume-original"])
        self.assertEqual(details["qt"]["steps"]["reload"], "restart_required")
        self.assertIn(details["qt5"]["status"], ("restart_required", "dependency_missing"))
        self.assertIn(details["qt6"]["status"], ("restart_required", "dependency_missing"))
        self.assertTrue(tm.verify_adapter("qt5", "lume-original", tm.THEMES["lume-original"], config_home=cfg))
        self.assertTrue(tm.verify_adapter("qt6", "lume-original", tm.THEMES["lume-original"], config_home=cfg))

        # Structured results exposed alongside adapters booleans in cmd_get().
        got = tm.cmd_get("lume-original")
        self.assertIn("adapter_results", got)
        self.assertIn("qt5", got["adapter_results"])
        self.assertIn("qt6", got["adapter_results"])

    def test_batch_d_fresh_install_defaults_all_external_adapters_disabled(self):
        # Presence of unrelated app configs alone must NEVER imply integration consent.
        cfg = Path(self._tmpdir.name) / "home" / ".config"
        tm.GHOSTTY_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.GHOSTTY_CONFIG_PATH.write_text("theme = Adwaita\n", encoding="utf-8")
        (cfg / "btop").mkdir(parents=True, exist_ok=True)
        (cfg / "btop" / "btop.conf").write_text('color_theme = "Default"\n', encoding="utf-8")

        prefs = tm.load_adapter_preferences()
        self.assertTrue(all(not v for v in prefs.values()), prefs)

        res = tm.cmd_set("lume-original")
        self.assertTrue(res["ok"])
        self.assertEqual(res["current"], "lume-original")
        self.assertTrue(res["adapters"]["lume-shell"])
        for aid in ("kitty", "ghostty", "gtk", "qt", "btop", "hyprland", "labwc", "mango"):
            self.assertFalse(res["adapters"][aid], aid)
        # Existing app configs untouched while Lume internal theme switched cleanly.
        self.assertEqual(tm.GHOSTTY_CONFIG_PATH.read_text(encoding="utf-8"), "theme = Adwaita\n")
        self.assertEqual((cfg / "btop" / "btop.conf").read_text(encoding="utf-8"), 'color_theme = "Default"\n')

    def test_batch_d_upgrade_preserves_owned_adapter_preferences(self):
        cfg = Path(self._tmpdir.name) / "home" / ".config"
        # Historical Lume markers without explicit consent must NOT auto-enable on upgrade;
        # they stay preserved and surface as 'awaiting_consent' until user authorizes.
        tm.KITTY_CONFIG_PATH.write_text(
            "font_size 11\n# BEGIN Lume Shell theme integration\ninclude foo.conf\n# END Lume Shell theme integration\n",
            encoding="utf-8",
        )
        tm.GHOSTTY_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.GHOSTTY_CONFIG_PATH.write_text("theme = Adwaita\n", encoding="utf-8")
        pstate = tm.load_adapter_preferences_state()
        self.assertFalse(pstate["prefs"]["kitty"])
        self.assertFalse(pstate["prefs"]["ghostty"])
        self.assertEqual(pstate["consent"]["kitty"], "awaiting_consent")
        self.assertEqual(pstate["consent"]["ghostty"], "third_party")

        # Explicit persisted consent DOES survive across upgrades cleanly.
        tm.save_adapter_preferences({**pstate["prefs"], "kitty": True})
        reloaded = tm.load_adapter_preferences_state()
        self.assertTrue(reloaded["prefs"]["kitty"])
        self.assertFalse(reloaded["prefs"]["ghostty"])
        self.assertEqual(reloaded["consent"]["kitty"], "confirmed")

    def test_batch_d_enable_disable_retry_and_safe_restore(self):
        # Enable kitty cleanly, keep custom user lines intact across restore & disable.
        res_on = tm.cmd_set_adapter("kitty", True)
        self.assertTrue(res_on["ok"])
        self.assertTrue(res_on["enabled"])
        self.assertTrue(tm.KITTY_THEME_FILE.is_file())
        self.assertIn("# BEGIN Lume Shell theme integration", tm.KITTY_CONFIG_PATH.read_text(encoding="utf-8"))

        res_retry = tm.cmd_retry_adapter("kitty")
        self.assertTrue(res_retry["ok"])
        self.assertTrue(res_retry["synced"])

        res_off = tm.cmd_set_adapter("kitty", False)
        self.assertTrue(res_off["ok"])
        self.assertFalse(res_off["enabled"])
        self.assertEqual(
            {i["id"]: i["status"] for i in res_off["integrations"]}["kitty"],
            "disabled",
        )

        # Safe restore removes only Lume block & keeps user's `font_size 11`.
        res_restore = tm.cmd_restore_adapter("kitty")
        self.assertTrue(res_restore["ok"])
        self.assertFalse(tm.KITTY_THEME_FILE.exists())
        kitty_cfg = tm.KITTY_CONFIG_PATH.read_text(encoding="utf-8")
        self.assertIn("font_size 11", kitty_cfg)
        self.assertNotIn("Lume Shell theme integration", kitty_cfg)

    def test_batch_d_diagnose_is_strictly_read_only_cli(self):
        import io
        import json as _json
        import shutil as _sh
        # Empty STATE_DIR before diagnose
        if tm.STATE_DIR.exists():
            _sh.rmtree(tm.STATE_DIR)
        self.assertFalse(tm.STATE_DIR.exists())

        buf = io.StringIO()
        with patch.object(sys, "argv", [str(SCRIPT_PATH), "diagnose"]), \
                patch("sys.stdout", buf):
            rc = tm.main()
        self.assertEqual(rc, 0)
        # Strictly read-only: no STATE_DIR, no theme.json, no lock, no caches created.
        self.assertFalse(tm.STATE_DIR.exists())
        self.assertFalse(tm.STATE_FILE.exists())
        self.assertFalse(tm.CANONICAL_PALETTE_FILE.exists())

        report = _json.loads(buf.getvalue())
        self.assertTrue(report["readOnly"])
        self.assertEqual(report["schemaVersion"], 1)
        self.assertEqual(report["activeTheme"], tc.DEFAULT_THEME)
        self.assertIn("compositor", report)
        self.assertIn("stylingEngines", report)
        self.assertIn("integrations", report)
        self.assertEqual({i["id"] for i in report["integrations"]}, set(tm.EXTERNAL_ADAPTER_IDS))

    def test_batch_d_qml_integrations_component_and_theme_state_wiring(self):
        repo = Path(__file__).resolve().parent.parent
        qml_state = (repo / "services" / "ThemeState.qml").read_text(encoding="utf-8")
        integrations_qml = (repo / "launcher" / "ThemeIntegrationsSection.qml").read_text(encoding="utf-8")
        pane_qml = (repo / "launcher" / "ThemePreviewPane.qml").read_text(encoding="utf-8")
        qmldir = (repo / "launcher" / "qmldir").read_text(encoding="utf-8")
        for fn in ("setAdapterEnabled", "retryAdapter", "restoreAdapter", "runDiagnose"):
            self.assertIn(fn, qml_state)
        self.assertIn("ThemeIntegrationsSection", qmldir)
        self.assertIn("ThemeIntegrationsSection", pane_qml)
        self.assertIn("DIAGNÓSTICO", integrations_qml.upper())

    def test_batch_e_valid_minimal_and_full_community_theme_discovery_and_activation(self):
        import json as _json
        ut_dir = Path(os.environ["XDG_DATA_HOME"]) / "lume-shell" / "themes"
        ut_dir.mkdir(parents=True, exist_ok=True)
        minimal = {
            "schemaVersion": 1,
            "id": "neon-mint",
            "name": "Neon Mint",
            "author": "Community Author",
            "license": "MIT",
            "variants": {
                "dark": {
                    "colors": {
                        "backgroundOpaque": "#0d1514",
                        "surface": "#152321",
                        "foreground": "#e2f5f2",
                        "accent": "#38e8c6",
                    },
                    "functionalAccents": {
                        "navigation": "#38e8c6",
                        "media": "#a78bfa",
                    },
                },
                "light": {
                    "colors": {
                        "backgroundOpaque": "#edf7f5",
                        "surface": "#ffffff",
                        "foreground": "#152826",
                        "accent": "#007a67",
                    }
                },
            },
        }
        (ut_dir / "neon-mint.json").write_text(_json.dumps(minimal), encoding="utf-8")

        listed = tm.cmd_list()
        self.assertTrue(listed["ok"])
        self.assertEqual(listed["user_theme_errors"], [])
        self.assertIn("neon-mint", {t["id"] for t in listed["user_themes"]})
        self.assertIn("neon-mint-light", {t["id"] for t in listed["user_themes"]})

        # Ghostty adapter works for user-installed themes using lume-user-<id>.
        tm.save_adapter_preferences({"ghostty": True})
        tm.GHOSTTY_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.GHOSTTY_CONFIG_PATH.write_text("theme = Lume Original\n", encoding="utf-8")
        applied = tm.cmd_set("neon-mint")
        self.assertTrue(applied["ok"])
        self.assertEqual(applied["current"], "neon-mint")
        self.assertEqual(applied["origin"], "user")
        self.assertTrue(applied["adapters"]["ghostty"])
        self.assertTrue((tm.GHOSTTY_THEMES_DIR / "lume-user-neon-mint").is_file())
        # Derived optional tokens populated deterministically.
        self.assertIn("surfaceHover", applied["theme"]["colors"])
        self.assertIn("red", applied["theme"]["colors"])
        self.assertEqual(applied["variants"]["neon-mint"]["origin"], "user")

    def test_batch_e_import_export_and_safe_removal(self):
        import json as _json
        exp_path = Path(self._tmpdir.name) / "exported-lume.json"
        exp = tm.cmd_export_theme("lume-original", str(exp_path))
        self.assertTrue(exp["ok"])
        self.assertTrue(exp_path.is_file())
        exported_data = _json.loads(exp_path.read_text(encoding="utf-8"))
        self.assertEqual(exported_data["schemaVersion"], 1)

        # Customize ID and import cleanly into XDG data home.
        exported_data["id"] = "my-custom-lume"
        exported_data["family"] = "my-custom-lume"
        exported_data["name"] = "My Custom Lume"
        exported_data["variants"]["dark"]["id"] = "my-custom-lume"
        pkg_file = Path(self._tmpdir.name) / "custom.json"
        pkg_file.write_text(_json.dumps(exported_data), encoding="utf-8")

        imp1 = tm.cmd_import_theme(str(pkg_file))
        self.assertTrue(imp1["ok"])
        self.assertEqual(tm.cmd_set("my-custom-lume")["current"], "my-custom-lume")

        # Duplicate install blocked without --overwrite; permitted with overwrite=True.
        imp_dup = tm.cmd_import_theme(str(pkg_file), overwrite=False)
        self.assertFalse(imp_dup["ok"])
        self.assertTrue(tm.cmd_import_theme(str(pkg_file), overwrite=True)["ok"])

        # Cannot remove built-in official theme.
        refuse = tm.cmd_remove_theme("lume-original")
        self.assertFalse(refuse["ok"])

        # Removing active user theme restores safe default cleanly.
        rem = tm.cmd_remove_theme("my-custom-lume")
        self.assertTrue(rem["ok"])
        self.assertEqual(rem["current"], tc.DEFAULT_THEME)

    def test_batch_e_rejects_malformed_executable_traversal_oversized_and_duplicates(self):
        import json as _json
        import theme_schema as ts
        reserved = set(tc.OFFICIAL_THEMES.keys())
        base_valid = {
            "schemaVersion": 1,
            "id": "safe-test",
            "name": "Safe Test",
            "license": "MIT",
            "variants": {
                "dark": {
                    "colors": {
                        "backgroundOpaque": "#10131c",
                        "surface": "#171c29",
                        "foreground": "#e6edf7",
                        "accent": "#36d9e7",
                    }
                }
            },
        }

        bad_cases = [
            {**base_valid, "schemaVersion": 99},
            {**base_valid, "id": "../evil"},
            {**base_valid, "id": "lume-original"},
            {**base_valid, "script": "rm -rf /"},
            {
                **base_valid,
                "variants": {
                    "dark": {
                        "qml": "Qt.quit()",
                        "colors": base_valid["variants"]["dark"]["colors"],
                    }
                },
            },
            {
                **base_valid,
                "variants": {
                    "dark": {
                        "colors": {
                            **base_valid["variants"]["dark"]["colors"],
                            "accent": "not-a-hex",
                        }
                    }
                },
            },
        ]
        for bad in bad_cases:
            with self.assertRaises(ts.ThemeValidationError):
                ts.validate_theme_package(bad, reserved_official_ids=reserved)

        # Discovery isolates oversized/duplicate/symlinked/malformed files cleanly.
        ut_dir = Path(os.environ["XDG_DATA_HOME"]) / "lume-shell" / "themes"
        ut_dir.mkdir(parents=True, exist_ok=True)
        (ut_dir / "a-valid.json").write_text(_json.dumps(base_valid), encoding="utf-8")
        (ut_dir / "b-dup.json").write_text(_json.dumps(base_valid), encoding="utf-8")
        (ut_dir / "c-bad.json").write_text("{broken json", encoding="utf-8")
        (ut_dir / "d-huge.json").write_text("{" + (" " * (ts.MAX_THEME_FILE_BYTES + 16)) + "}", encoding="utf-8")

        listed = tm.cmd_list()
        self.assertIn("safe-test", {t["id"] for t in listed["user_themes"]})
        self.assertGreaterEqual(len(listed["user_theme_errors"]), 3)

    def test_batch_f_labwc_stacking_tokens_and_qml_dock_readiness(self):
        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        light = tc.OFFICIAL_THEMES["lume-original-light"]
        self.assertTrue(tm.sync_labwc_theme(palette=light, config_home=cfg_home))
        override = (cfg_home / "labwc" / "themerc-override").read_text(encoding="utf-8")
        self.assertIn("window.active.button.hover.image.color:", override)
        self.assertIn("snapping.overlay.region.border.color:", override)
        self.assertIn("menu.title.text.color: #ffffff", override)

        repo = Path(__file__).resolve().parent.parent
        theme_qml = (repo / "Theme.qml").read_text(encoding="utf-8")
        for tok in ("dockSurface", "dockBorder", "taskbarActiveIndicator", "taskbarSurfaceHover"):
            self.assertIn(tok, theme_qml)

    def test_hardening_ownership_and_non_destructive_restoration(self):
        import json as _json
        import shutil as _shutil

        cfg_home = Path(os.environ["XDG_CONFIG_HOME"])
        dark = tc.OFFICIAL_THEMES["lume-original"]

        # 1. Generic "Generated by" without explicit Lume signature must NOT grant ownership.
        tm.HYPRLOCK_COLORS_CONF.parent.mkdir(parents=True, exist_ok=True)
        tm.HYPRLOCK_COLORS_CONF.write_text("# Generated by custom-user-script\n$accent = rgb(ff0000)\n", encoding="utf-8")
        self.assertFalse(tm.sync_hyprlock_theme(palette=dark))
        res_hl_conflict = tm.restore_adapter_config("hyprlock", config_home=cfg_home)
        self.assertFalse(res_hl_conflict["ok"])
        self.assertEqual(res_hl_conflict["status"], "conflict")
        self.assertIn("custom-user-script", tm.HYPRLOCK_COLORS_CONF.read_text(encoding="utf-8"))

        # 2. Symlink destination must be rejected safely without following or deleting.
        real_target = Path(os.environ["HOME"]) / "precious-user-file.conf"
        real_target.write_text("KEEP_ME = 1\n", encoding="utf-8")
        tm.HYPRLOCK_COLORS_CONF.unlink()
        tm.HYPRLOCK_COLORS_CONF.symlink_to(real_target)
        self.assertFalse(tm.sync_hyprlock_theme(palette=dark))
        res_hl_sym = tm.restore_adapter_config("hyprlock", config_home=cfg_home)
        self.assertFalse(res_hl_sym["ok"])
        self.assertEqual(res_hl_sym["status"], "conflict")
        self.assertEqual(real_target.read_text(encoding="utf-8"), "KEEP_ME = 1\n")
        tm.HYPRLOCK_COLORS_CONF.unlink()

        # 3. Kvantum directory with unknown extra file: owned files removed, unknown file & dir kept.
        kv_dir = cfg_home / "Kvantum" / "chameleon"
        kv_dir.mkdir(parents=True, exist_ok=True)
        owned_kv = kv_dir / "chameleon.kvconfig"
        kv_txt = "# Generated by Lume Shell Theme Manager — kvantum\n[%General]\n"
        owned_kv.write_text(kv_txt, encoding="utf-8")
        tm.save_ownership_record(
            tm.STATE_DIR,
            "qt",
            kv_dir,
            operation="dir",
            original_existed=False,
            managed_files={"chameleon.kvconfig": tm.sha256_text(kv_txt)},
        )
        unknown_asset = kv_dir / "user-custom-overlay.svg"
        unknown_asset.write_text("<svg>user</svg>\n", encoding="utf-8")
        res_qt = tm.restore_adapter_config("qt", config_home=cfg_home)
        self.assertFalse(res_qt["ok"])
        self.assertFalse(owned_kv.exists())
        self.assertTrue(unknown_asset.is_file())
        self.assertTrue(kv_dir.is_dir())
        unknown_asset.unlink()
        res_qt_clean = tm.restore_adapter_config("qt", config_home=cfg_home)
        self.assertTrue(res_qt_clean["ok"])
        self.assertFalse(kv_dir.exists())

        # Legacy Kvantum selector is restored only with an ownership record; user values remain untouched.
        kv_root = cfg_home / "Kvantum"
        kv_root.mkdir(parents=True, exist_ok=True)
        user_kv = kv_root / "kvantum.kvconfig"
        user_kv.write_text("[General]\ntheme=chameleon\n", encoding="utf-8")
        tm.restore_adapter_config("qt", config_home=cfg_home)
        self.assertEqual(user_kv.read_text(encoding="utf-8"), "[General]\ntheme=chameleon\n")

        # Legacy generated Kvantum themes require their explicit Lume marker;
        # only known generated files are removed when no ownership record exists.
        legacy_dir = kv_root / "chameleon"
        legacy_dir.mkdir(parents=True)
        legacy_theme = legacy_dir / "chameleon.kvconfig"
        legacy_theme.write_text("# Generated by Lume Shell Theme Manager — kvantum\n[%General]\n", encoding="utf-8")
        legacy_user_asset = legacy_dir / "user-overlay.svg"
        legacy_user_asset.write_text("<svg/>\n", encoding="utf-8")
        tm.restore_adapter_config("qt", config_home=cfg_home)
        self.assertFalse(legacy_theme.exists())
        self.assertTrue(legacy_user_asset.is_file())

        # 4. User-modified owned standalone file is preserved as conflict on restore.
        self.assertTrue(tm.sync_hyprlock_theme(palette=dark))
        tm.HYPRLOCK_COLORS_CONF.write_text(
            tm.HYPRLOCK_COLORS_CONF.read_text(encoding="utf-8") + "\n# user custom edit\n",
            encoding="utf-8",
        )
        res_hl_mod = tm.restore_adapter_config("hyprlock", config_home=cfg_home)
        self.assertFalse(res_hl_mod["ok"])
        self.assertEqual(res_hl_mod["status"], "conflict")
        self.assertIn("user custom edit", tm.HYPRLOCK_COLORS_CONF.read_text(encoding="utf-8"))

        # 5. Ghostty previous managed value restored while keeping external edits.
        tm.GHOSTTY_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.GHOSTTY_CONFIG_PATH.write_text("font-size = 11\ntheme = nord\n", encoding="utf-8")
        tm.save_adapter_preferences({**{aid: False for aid in tm.EXTERNAL_ADAPTER_IDS}, "ghostty": True})
        self.assertTrue(tm.sync_ghostty_theme("lume-original", palette=dark))
        txt = tm.GHOSTTY_CONFIG_PATH.read_text(encoding="utf-8") + "window-padding-x = 8\n"
        tm.GHOSTTY_CONFIG_PATH.write_text(txt, encoding="utf-8")
        res_ghost = tm.restore_adapter_config("ghostty", config_home=cfg_home)
        self.assertTrue(res_ghost["ok"])
        restored_ghost = tm.GHOSTTY_CONFIG_PATH.read_text(encoding="utf-8")
        self.assertIn("theme = nord", restored_ghost)
        self.assertIn("window-padding-x = 8", restored_ghost)
        # Idempotent second restore
        res_ghost_again = tm.restore_adapter_config("ghostty", config_home=cfg_home)
        self.assertTrue(res_ghost_again["ok"])
        self.assertEqual(res_ghost_again["status"], "noop")

        # 6. OSError during restore must return ok=False and status="failed".
        tm.GHOSTTY_CONFIG_PATH.write_text("theme = lume-original\n", encoding="utf-8")
        tm.save_ownership_record(
            tm.STATE_DIR,
            "ghostty",
            tm.GHOSTTY_CONFIG_PATH,
            operation="key_line",
            original_existed=True,
            original_values={"theme": "nord"},
            applied_values={"theme": "lume-original"},
        )
        with patch.object(tm, "atomic_write_text", side_effect=OSError("disk read-only")):
            res_err = tm.restore_adapter_config("ghostty", config_home=cfg_home)
        self.assertFalse(res_err["ok"])
        self.assertEqual(res_err["status"], "failed")
        _shutil.rmtree(kv_dir, ignore_errors=True)

    def test_hardening_opt_in_and_strict_consent_migration(self):
        import json as _json

        # Fresh state: all opt-in bypasses blocked.
        hy_res = tm.cmd_sync_hyprlock()
        self.assertFalse(hy_res["ok"])
        self.assertTrue(hy_res.get("skipped"))
        self.assertFalse(tm.HYPRLOCK_COLORS_CONF.exists())

        rg_res = tm.cmd_sync_regreet()
        self.assertFalse(rg_res["ok"])
        self.assertTrue(rg_res.get("skipped"))

        # Explicit authorization (used by pkexec helper) succeeds without enabling user pref.
        with patch.object(tm, "sync_regreet_theme", return_value=True) as mock_rg:
            rg_auth = tm.cmd_sync_regreet(authorize=True)
        self.assertTrue(rg_auth["ok"])
        mock_rg.assert_called_once()
        self.assertFalse(tm.load_adapter_preferences()["regreet"])

        # cmd_update_wallpaper cache hit must NOT touch disabled adapters.
        wall = Path(os.environ["HOME"]) / "wall.png"
        wall.write_bytes(b"fake-png")
        tm.CHAMELEON_PALETTE_FILE.parent.mkdir(parents=True, exist_ok=True)
        tm.CHAMELEON_PALETTE_FILE.write_text(
            _json.dumps({
                "algorithm": "material-tonal-spot-2021-v2",
                "wallpaper": str(wall),
                "wallpaper_mtime": wall.stat().st_mtime,
                "sourceColor": "#36d9e7",
                "variants": {
                    "chameleon": tc.OFFICIAL_THEMES["lume-original"],
                    "chameleon-light": tc.OFFICIAL_THEMES["lume-original-light"],
                    "chameleon-oled": tc.OFFICIAL_THEMES["lume-original-oled"],
                },
                "colors": [],
            }),
            encoding="utf-8",
        )
        with patch.object(tm, "sync_mango_theme") as m_mango, \
             patch.object(tm, "sync_fastfetch_theme") as m_ff, \
             patch.object(tm, "sync_omarchy_theme") as m_om, \
             patch.object(tm, "sync_regreet_theme") as m_reg:
            wp_res = tm.cmd_update_wallpaper(str(wall))
        self.assertTrue(wp_res["ok"])
        m_mango.assert_not_called()
        m_ff.assert_not_called()
        m_om.assert_not_called()
        m_reg.assert_not_called()

        # retry-adapter on disabled adapter must NOT silently enable it.
        retry_res = tm.cmd_retry_adapter("hyprlock")
        self.assertFalse(retry_res["ok"])
        self.assertFalse(tm.load_adapter_preferences()["hyprlock"])

        # String "false", unknown version, invalid JSON fail conservatively without legacy fallback.
        tm.ADAPTERS_FILE.parent.mkdir(parents=True, exist_ok=True)
        tm.ADAPTERS_FILE.write_text(_json.dumps({"adapters": {"kitty": {"ok": True}}}), encoding="utf-8")
        tm.ADAPTER_PREFS_FILE.write_text(_json.dumps({"schemaVersion": 1, "adapters": {"kitty": "false", "hyprlock": "true"}}), encoding="utf-8")
        prefs_report = tm.load_adapter_preferences_state()
        self.assertFalse(prefs_report["prefs"]["kitty"])
        self.assertFalse(prefs_report["prefs"]["hyprlock"])
        self.assertGreaterEqual(len(prefs_report["errors"]), 1)

        tm.ADAPTER_PREFS_FILE.write_text("{corrupt-json", encoding="utf-8")
        corrupt_report = tm.load_adapter_preferences_state()
        self.assertTrue(all(not v for v in corrupt_report["prefs"].values()))

        # Absent preferences file + historical adapters.json yields awaiting_consent (disabled),
        # while pre-existing user kitty.conf without Lume block stays third_party.
        tm.ADAPTERS_FILE.write_text(
            _json.dumps({"kitty": {"ok": True}, "hyprland": {"ok": True}}),
            encoding="utf-8",
        )
        tm.ADAPTER_PREFS_FILE.unlink()
        hist_report = tm.load_adapter_preferences_state()
        self.assertFalse(hist_report["prefs"]["kitty"])
        self.assertFalse(hist_report["prefs"]["hyprland"])
        self.assertEqual(hist_report["consent"]["kitty"], "third_party")
        self.assertEqual(hist_report["consent"]["hyprland"], "awaiting_consent")

    def test_hardening_status_and_error_propagation(self):
        with patch.object(tm, "sync_hyprlock_theme", return_value=False):
            set_res = tm.cmd_set_adapter("hyprlock", True)
        self.assertTrue(set_res["preferenceSaved"])
        self.assertTrue(set_res["syncAttempted"])
        self.assertFalse(set_res["ok"])
        self.assertEqual(set_res["adapter"], "hyprlock")
        self.assertTrue(set_res["error"])
        self.assertTrue(tm.load_adapter_preferences()["hyprlock"])

        # Restore conflict leaves ok=False and error populated.
        tm.HYPRLOCK_COLORS_CONF.parent.mkdir(parents=True, exist_ok=True)
        tm.HYPRLOCK_COLORS_CONF.write_text("# user file\n", encoding="utf-8")
        rest_res = tm.cmd_restore_adapter("hyprlock")
        self.assertFalse(rest_res["ok"])
        self.assertEqual(rest_res["status"], "conflict")
        self.assertTrue(rest_res["error"])

    def test_hardening_registry_collisions_limits_and_active_theme_removal(self):
        import json as _json
        import theme_schema as ts

        dark_colors = {
            "backgroundOpaque": "#10131C",
            "surface": "#171C29",
            "foreground": "#E6EDF7",
            "accent": "#36D9E7",
        }
        # Collisions against internal IDs always fail even with default kwargs;
        # full catalog collisions fail with runtime reserved registry kwargs.
        for internal_id in ("default", "chameleon", "lume-shell"):
            with self.assertRaises(ts.ThemeValidationError):
                ts.validate_theme_package({
                    "schemaVersion": 1,
                    "id": internal_id,
                    "name": "Internal Collision",
                    "author": "Tester",
                    "license": "MIT",
                    "variants": {"dark": {"colors": dark_colors}},
                })
        for bad_id in ("tokyo-night", "ghostty", "dracula-pro", "lume-original", "chameleon-oled", "default"):
            with self.assertRaises(ts.ThemeValidationError):
                ts.validate_theme_package({
                    "schemaVersion": 1,
                    "id": bad_id,
                    "name": "Collision Test",
                    "author": "Tester",
                    "license": "MIT",
                    "variants": {"dark": {"colors": dark_colors}},
                }, **tm._reserved_registry_kwargs())

        # Deep JSON nesting & invalid UTF-8 rejected safely.
        ut_dir = Path(os.environ["XDG_DATA_HOME"]) / "lume-shell" / "themes"
        ut_dir.mkdir(parents=True, exist_ok=True)
        bad_utf = Path(os.environ["HOME"]) / "bad-utf8.json"
        bad_utf.write_bytes(b"\xff\xfe\xfd")
        res_utf = tm.cmd_import_theme(str(bad_utf))
        self.assertFalse(res_utf["ok"])

        deep = Path(os.environ["HOME"]) / "deep.json"
        deep.write_text("[" * (ts.MAX_JSON_DEPTH + 10) + "0" + "]" * (ts.MAX_JSON_DEPTH + 10), encoding="utf-8")
        res_deep = tm.cmd_import_theme(str(deep))
        self.assertFalse(res_deep["ok"])

        # Pre-write family/variant collision across distinct packages prevents disk write.
        pkg1 = Path(os.environ["HOME"]) / "pkg1.json"
        pkg1.write_text(_json.dumps({
            "schemaVersion": 1,
            "id": "custom-one",
            "family": "shared-fam",
            "name": "Custom One",
            "author": "Tester",
            "license": "MIT",
            "variants": {"dark": {"id": "custom-one-dark", "colors": dark_colors}},
        }), encoding="utf-8")
        self.assertTrue(tm.cmd_import_theme(str(pkg1))["ok"])

        pkg2 = Path(os.environ["HOME"]) / "pkg2.json"
        pkg2.write_text(_json.dumps({
            "schemaVersion": 1,
            "id": "custom-two",
            "family": "shared-fam",
            "name": "Custom Two",
            "author": "Tester",
            "license": "MIT",
            "variants": {"dark": {"id": "custom-one-dark", "colors": dark_colors}},
        }), encoding="utf-8")
        col_res = tm.cmd_import_theme(str(pkg2), overwrite=True)
        self.assertFalse(col_res["ok"])
        self.assertFalse((ut_dir / "custom-two.json").exists())

        # Removing active community theme persists DEFAULT_THEME, clears stale caches, syncs enabled adapters only.
        tm.GHOSTTY_CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tm.GHOSTTY_CONFIG_PATH.write_text("theme = nord\n", encoding="utf-8")
        self.assertTrue(tm.cmd_set("custom-one-dark")["ok"])
        tm.save_adapter_preferences({**{aid: False for aid in tm.EXTERNAL_ADAPTER_IDS}, "ghostty": True})
        custom_pal = tm.cmd_get("custom-one-dark")["theme"]
        self.assertTrue(tm.sync_ghostty_theme("custom-one-dark", palette=custom_pal))
        with patch.object(tm, "apply_all_adapters", return_value={}) as mock_apply:
            rem = tm.cmd_remove_theme("custom-one")
        self.assertTrue(rem["ok"])
        self.assertTrue(rem["fallbackApplied"])
        self.assertEqual(rem["current"], tc.DEFAULT_THEME)
        self.assertEqual(rem["removedVariantIds"], ["custom-one-dark"])
        self.assertFalse((tm.GHOSTTY_THEMES_DIR / "lume-user-custom-one-dark").exists())
        mock_apply.assert_called_once()
        # Simulate real canonical palette update when fallback applies & confirm reload does NOT resurrect removed theme.
        tm.export_canonical_palette(rem["theme"])
        reloaded = tm.cmd_get()
        self.assertEqual(reloaded["current"], tc.DEFAULT_THEME)
        pal_saved = _json.loads(tm.CANONICAL_PALETTE_FILE.read_text(encoding="utf-8"))
        self.assertEqual(pal_saved.get("id"), tc.DEFAULT_THEME)

    def test_hardening_diagnose_zero_filesystem_mutations(self):
        import json as _json

        home = Path(os.environ["HOME"])
        roots = [
            Path(os.environ["XDG_CONFIG_HOME"]),
            Path(os.environ["XDG_DATA_HOME"]),
            Path(os.environ.get("XDG_STATE_HOME", home / ".local" / "state")),
            Path(os.environ["XDG_CACHE_HOME"]),
            tm.STATE_DIR,
            tm.HYPR_CACHE_DIR,
        ]

        def snapshot(dirs):
            snap = []
            for r in dirs:
                if not r.exists():
                    continue
                for p in sorted(r.rglob("*")):
                    st = p.lstat()
                    snap.append((str(p), st.st_mode, st.st_size, int(st.st_mtime_ns)))
            return snap

        before = snapshot(roots)
        diag = tm.cmd_diagnose()
        human = tm.format_diagnose_human(diag)
        after = snapshot(roots)
        self.assertEqual(before, after)
        self.assertEqual(diag["activeTheme"], tc.DEFAULT_THEME)
        self.assertIn("preferenceStatus", diag)
        self.assertIn("registryCollisions", diag)
        self.assertIn("Diagnóstico de Temas", human)
        for item in diag["integrations"]:
            self.assertIn("consentState", item)
            self.assertIn("ownershipCertainty", item)
            self.assertFalse(item["runtimeAppearanceVerified"])
            self.assertIn("restoreAvailable", item)


if __name__ == "__main__":
    unittest.main()
