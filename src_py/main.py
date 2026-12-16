import sys
from pathlib import Path

from pyrodock import run


def main() -> int:
    config_path = Path(sys.argv.pop(1)) if len(sys.argv) > 1 else None
    return run(config_path)


if __name__ == "__main__":
    raise SystemExit(main())