"""Run under xvfb with the extracted setup directory as the working directory."""
import filecmp
import json
import os
import sys
import tempfile
from pathlib import Path

if len(sys.argv) != 2:
    raise SystemExit("Usage: test-linux-setup.py <probed AppImage>")
reference = Path(sys.argv[1]).resolve(strict=True)
sys.path.insert(0, str(Path.cwd()))
with tempfile.TemporaryDirectory() as home:
    os.environ["XDG_DATA_HOME"] = str(Path(home) / "User data")
    import install
    from gi.repository import Gio

    source = install.SOURCE / install.APP.name
    assert filecmp.cmp(source, reference, shallow=False), "Setup embeds a different AppImage"
    window = install.Setup()
    window.show_all()

    def check_progress():
        if window.done or window.action.get_sensitive():
            install.Gtk.main_quit()
            return False
        return True

    window.action.clicked()
    install.GLib.timeout_add(100, check_progress)
    install.GLib.timeout_add_seconds(60, install.Gtk.main_quit)
    install.Gtk.main()
    assert window.done, window.info.get_text()
    assert os.access(install.APP, os.X_OK)
    assert filecmp.cmp(install.APP, reference, shallow=False), "Setup installed a different AppImage"
    launcher = Gio.DesktopAppInfo.new_from_filename(str(install.ENTRY))
    assert launcher.supports_files()
    assert launcher.get_commandline() == f'"{install.APP}" %F'
    config = Path(__file__).resolve().parents[1] / "apps/desktop/src-tauri/tauri.conf.json"
    types = json.loads(config.read_text())["bundle"]["fileAssociations"]
    assert set(launcher.get_supported_types()) == {t["mimeType"] for t in types}
    assert install.Setup().action.get_label() == "Update"
    install.install()
    # An upgrade can retain the same size and timestamp; compare the bytes again.
    filecmp.clear_cache()
    assert filecmp.cmp(install.APP, reference, shallow=False), "Setup upgrade installed a different AppImage"
    source.unlink()
    try:
        install.install()
    except FileNotFoundError:
        assert install.APP.is_file()
    else:
        raise AssertionError("Setup accepted a missing AppImage")
