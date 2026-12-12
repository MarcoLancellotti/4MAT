"""Check binary contents without printing personal paths or matched strings."""
import os
import sys
from pathlib import Path

profile = Path(os.environ["USERPROFILE"])
variants = {str(profile).lower(), profile.as_posix().lower()}
needles = {s.encode(enc) for s in variants for enc in ("utf-8", "utf-16le")}
failed = False
for arg in sys.argv[1:]:
    path = Path(arg)
    data = path.read_bytes().lower()
    count = sum(data.count(marker) for marker in needles)
    print(f"{path.name}: {count}")
    failed |= count > 0
sys.exit(int(failed))
