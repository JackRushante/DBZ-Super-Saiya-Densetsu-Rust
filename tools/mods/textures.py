"""The `--textures` option of the map builders: one folder, or several separated by commas."""

import atexit
import shutil
import tempfile
from pathlib import Path


def folder(value) -> Path:
    """The folder that holds the textures of every folder `value` names (the later one wins a name): the folder itself
    when it names one, else a temporary copy of them all, deleted when the program ends."""
    names = str(value).split(",")
    if len(names) == 1:
        return Path(names[0])
    merged = Path(tempfile.mkdtemp(prefix="textures-"))
    atexit.register(shutil.rmtree, merged, True)
    for name in names:
        if not Path(name).is_dir():
            raise SystemExit(f"no textures folder {name} (--textures)")
        shutil.copytree(name, merged, dirs_exist_ok=True)
    return merged
