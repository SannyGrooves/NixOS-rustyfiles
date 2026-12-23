"""org.freedesktop.FileManager1 for rustyfiles.

"Show in folder" in a browser, a DAW or a KDE program calls this name on the session bus.
rustyfiles does not answer it itself, so this turns each call into its command line:
`rustyfiles folder...` and `rustyfiles --select file`. Places that are not on this computer
(trash:/, smb://) go to Dolphin, which can open them.
"""
import argparse
import os
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit

NAME = "org.freedesktop.FileManager1"
OBJECT = "/org/freedesktop/FileManager1"
METHODS = ("ShowFolders", "ShowItems", "ShowItemProperties")
INTERFACE = "<node><interface name='%s'>%s</interface></node>" % (NAME, "".join(
    f"<method name='{m}'><arg type='as' name='URIs' direction='in'/><arg type='s' name='StartupId' direction='in'/></method>"
    for m in METHODS))


def local_path(uri):
    """The file this address names on this computer, or None."""
    parts = urlsplit(uri)
    if parts.scheme != "file" or parts.netloc not in ("", "localhost"):
        return None
    # A file name need not be UTF-8: keep its bytes.
    path = unquote(parts.path, errors="surrogateescape")
    return path if path.startswith("/") and "\0" not in path else None


def elsewhere(uri):
    """Whether this is an address of another place, which only Dolphin opens."""
    match = re.match(r"([A-Za-z][A-Za-z0-9+.-]+):", uri)
    if not match:
        return False
    return match[1] != "file" or urlsplit(uri).netloc not in ("", "localhost")


def commands(method, uris, manager, other):
    """What to start for one call."""
    if method not in METHODS:
        return []
    paths = [path for path in map(local_path, uris) if path]
    remote = [uri for uri in uris if elsewhere(uri)]
    result = []
    items = paths
    if method == "ShowFolders":
        folders = [path for path in paths if os.path.isdir(path)]
        items = [path for path in paths if path not in folders]
        if folders:
            result.append([manager, *folders])
    # rustyfiles selects one file in a window: the first one of each folder.
    first = {}
    for path in items:
        first.setdefault(os.path.dirname(path.rstrip("/")), path)
    result += [[manager, "--select", path] for path in first.values()]
    if remote:
        result.append([other, *([] if method == "ShowFolders" else ["--select"]), *remote])
    return result


def serve(manager, other):
    from gi.repository import Gio, GLib

    loop = GLib.MainLoop()

    def start(command):
        try:
            child = subprocess.Popen(command, start_new_session=True)
        except OSError as error:
            print(f"{command[0]}: {error}", file=sys.stderr, flush=True)
            return
        # Collect it when it ends, so that no dead process stays in the list.
        GLib.child_watch_add(GLib.PRIORITY_DEFAULT, child.pid, lambda *_: None)

    def called(connection, sender, path, interface, method, parameters, invocation):
        uris, _startup_id = parameters.unpack()
        for command in commands(method, uris, manager, other):
            start(command)
        invocation.return_value(None)

    def acquired(connection, _name):
        node = Gio.DBusNodeInfo.new_for_xml(INTERFACE)
        connection.register_object(OBJECT, node.interfaces[0], called, None, None)

    def lost(connection, _name):
        loop.quit()

    Gio.bus_own_name(Gio.BusType.SESSION, NAME, Gio.BusNameOwnerFlags.NONE, acquired, None, lost)
    loop.run()


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--manager", default="rustyfiles")
    parser.add_argument("--other", default="dolphin")
    args = parser.parse_args()
    serve(args.manager, args.other)


if __name__ == "__main__":
    main()
